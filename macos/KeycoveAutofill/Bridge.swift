import Foundation

/// The extension's line to the running Keycove app: the app's AutoFill socket in the App Group folder, the same
/// messages the browser extension sends (4-byte little-endian length, then JSON). The app trusts only this
/// extension inside its own bundle there, so no pairing is needed.
final class Bridge {
    enum Failure: Error {
        /// Keycove isn't running (or this build has no App Group).
        case notRunning
        /// Keycove answered with an error.
        case keycove(code: String, message: String)
        case broken
    }

    private var socket: Int32 = -1
    private var next: UInt64 = 1

    deinit { close() }

    /// `~/Library/Group Containers/group.dev.xacnio.keycove/autofill.sock`.
    private static var path: String? {
        guard let group = Bundle.main.object(forInfoDictionaryKey: "KeycoveAppGroup") as? String,
              !group.hasPrefix("."),
              let folder = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else { return nil }
        return folder.appendingPathComponent("autofill.sock").path
    }

    private func connect() throws {
        if socket >= 0 { return }
        guard let path = Self.path else { throw Failure.notRunning }
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw Failure.notRunning }
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: address.sun_path) else {
            Darwin.close(fd)
            throw Failure.notRunning
        }
        withUnsafeMutableBytes(of: &address.sun_path) { buffer in
            buffer.copyBytes(from: bytes)
            buffer[bytes.count] = 0
        }
        let size = socklen_t(MemoryLayout<sockaddr_un>.size)
        let connected = withUnsafePointer(to: &address) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { Darwin.connect(fd, $0, size) }
        }
        guard connected == 0 else {
            Darwin.close(fd)
            throw Failure.notRunning
        }
        var noSignal: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &noSignal, socklen_t(MemoryLayout<Int32>.size))
        socket = fd
    }

    func close() {
        if socket >= 0 { Darwin.close(socket) }
        socket = -1
    }

    /// Sends one request and waits for its answer. Blocking: call it off the main thread.
    func ask(_ request: [String: Any]) throws -> [String: Any] {
        try connect()
        var message = request
        message["id"] = next
        next += 1
        do {
            try write(JSONSerialization.data(withJSONObject: message))
            let answer = try read()
            guard let reply = try JSONSerialization.jsonObject(with: answer) as? [String: Any] else { throw Failure.broken }
            if reply["type"] as? String == "error" {
                throw Failure.keycove(code: reply["code"] as? String ?? "", message: reply["message"] as? String ?? "")
            }
            return reply
        } catch let failure as Failure {
            if case .keycove = failure {} else { close() }
            throw failure
        } catch {
            close()
            throw Failure.broken
        }
    }

    private func write(_ data: Data) throws {
        var length = UInt32(data.count).littleEndian
        var frame = Data(bytes: &length, count: 4)
        frame.append(data)
        try frame.withUnsafeBytes { buffer in
            var sent = 0
            while sent < buffer.count {
                let written = Darwin.write(socket, buffer.baseAddress! + sent, buffer.count - sent)
                guard written > 0 else { throw Failure.broken }
                sent += written
            }
        }
    }

    private func read() throws -> Data {
        let head = try readExactly(4)
        let length = head.withUnsafeBytes { UInt32(littleEndian: $0.loadUnaligned(as: UInt32.self)) }
        guard length <= 1024 * 1024 else { throw Failure.broken }
        return try readExactly(Int(length))
    }

    private func readExactly(_ count: Int) throws -> Data {
        var data = Data(count: count)
        var got = 0
        try data.withUnsafeMutableBytes { buffer in
            while got < count {
                let read = Darwin.read(socket, buffer.baseAddress! + got, count - got)
                guard read > 0 else { throw Failure.broken }
                got += read
            }
        }
        return data
    }
}
