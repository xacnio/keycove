// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import Security

/// Connection to the running app's AutoFill socket in the App Group folder. Same messages as the browser
/// extension (4-byte little-endian length, then JSON). The app trusts only this extension in its own
/// bundle, so no pairing; the extension talks only to Keycove signed by its own team, since any program
/// could wait at the socket and be given the master password.
final class Bridge {
    enum Failure: Error {
        /// Keycove isn't running, or this build has no App Group.
        case notRunning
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
        guard Self.isKeycove(fd) else {
            Darwin.close(fd)
            throw Failure.notRunning
        }
        var noSignal: Int32 = 1
        setsockopt(fd, SOL_SOCKET, SO_NOSIGPIPE, &noSignal, socklen_t(MemoryLayout<Int32>.size))
        socket = fd
    }

    /// The program at the other end, by the audit token the kernel gives (a process id could be reused).
    private static func isKeycove(_ fd: Int32) -> Bool {
        var token = audit_token_t()
        var size = socklen_t(MemoryLayout<audit_token_t>.size)
        // SOL_LOCAL, LOCAL_PEERTOKEN (sys/un.h).
        guard getsockopt(fd, 0, 0x006, &token, &size) == 0, size == socklen_t(MemoryLayout<audit_token_t>.size) else { return false }
        let data = withUnsafeBytes(of: &token) { Data($0) }
        guard let team = ownTeam else { return false }
        var code: SecCode?
        var requirement: SecRequirement?
        let text = "anchor apple generic and identifier \"dev.xacnio.keycove.desktop\" and certificate leaf[subject.OU] = \"\(team)\""
        guard SecCodeCopyGuestWithAttributes(nil, [kSecGuestAttributeAudit: data] as CFDictionary, [], &code) == errSecSuccess,
              SecRequirementCreateWithString(text as CFString, [], &requirement) == errSecSuccess,
              let code, let requirement else { return false }
        return SecCodeCheckValidity(code, [], requirement) == errSecSuccess
    }

    private static let ownTeam: String? = {
        var own: SecCode?
        guard SecCodeCopySelf([], &own) == errSecSuccess, let own else { return nil }
        var still: SecStaticCode?
        guard SecCodeCopyStaticCode(own, [], &still) == errSecSuccess, let still else { return nil }
        var info: CFDictionary?
        guard SecCodeCopySigningInformation(still, SecCSFlags(rawValue: kSecCSSigningInformation), &info) == errSecSuccess else { return nil }
        let team = (info as? [String: Any])?[kSecCodeInfoTeamIdentifier as String] as? String
        // Goes into the requirement as text.
        return team.flatMap { $0.isEmpty || !$0.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber) } ? nil : $0 }
    }()

    func close() {
        if socket >= 0 { Darwin.close(socket) }
        socket = -1
    }

    /// Blocking: call off the main thread.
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
