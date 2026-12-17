import Foundation

/// Google Drive's hidden app folder (`drive.appdata`), the same calls as the desktop's `keycove-drive`. Everything put there is
/// already sealed by the vault key.
struct DriveFile: Equatable {
    var id: String
    var name: String
    /// ISO-8601, as Drive reports it.
    var modified: String
}

/// Google answered with an error status. 401: the access token is no longer good.
struct DriveError: LocalizedError {
    var status: Int
    var message: String

    var errorDescription: String? { "Drive \(status): \(message)" }
}

struct Drive {
    let token: String

    private static let api = "https://www.googleapis.com/drive/v3"
    private static let upload = "https://www.googleapis.com/upload/drive/v3"
    private static let maxDownload = 256 * 1024 * 1024

    private static let unreserved = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")

    private static func encode(_ value: String) -> String {
        value.addingPercentEncoding(withAllowedCharacters: unreserved) ?? value
    }

    private func request(_ url: String, query: [(String, String)] = [], method: String = "GET") -> URLRequest {
        var components = URLComponents(string: url)!
        // `URLQueryItem` leaves "+" and "&" alone, which a query value must not: encode by hand.
        if !query.isEmpty {
            components.percentEncodedQueryItems = query.map {
                URLQueryItem(name: Drive.encode($0.0), value: Drive.encode($0.1))
            }
        }
        var built = URLRequest(url: components.url!)
        built.httpMethod = method
        built.timeoutInterval = 60
        built.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return built
    }

    private func send(_ request: URLRequest, body: Data? = nil) async throws -> Data {
        let data: Data
        let response: URLResponse
        if let body {
            (data, response) = try await URLSession.shared.upload(for: request, from: body)
        } else {
            (data, response) = try await URLSession.shared.data(for: request)
        }
        let status = (response as? HTTPURLResponse)?.statusCode ?? 0
        if data.count > Drive.maxDownload { throw DriveError(status: status, message: "Drive file too large") }
        guard (200...299).contains(status) else {
            let message = (try? JSONSerialization.jsonObject(with: data) as? [String: Any])
                .flatMap { $0["error"] as? [String: Any] }
                .flatMap { $0["message"] as? String }
            throw DriveError(status: status, message: message ?? String(decoding: data.prefix(200), as: UTF8.self))
        }
        return data
    }

    private func file(_ json: [String: Any]) -> DriveFile? {
        guard let id = json["id"] as? String, let name = json["name"] as? String else { return nil }
        return DriveFile(id: id, name: name, modified: json["modifiedTime"] as? String ?? "")
    }

    private func object(_ data: Data) -> [String: Any] {
        (try? JSONSerialization.jsonObject(with: data) as? [String: Any]) ?? [:]
    }

    private func pathComponent(_ id: String) -> String {
        id.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed.subtracting(CharacterSet(charactersIn: "/"))) ?? id
    }

    /// The signed-in account's address, for the settings.
    func email() async throws -> String {
        let data = try await send(request("\(Drive.api)/about", query: [("fields", "user(emailAddress)")]))
        let user = object(data)["user"] as? [String: Any]
        return user?["emailAddress"] as? String ?? ""
    }

    /// Files in the app folder whose names start with `prefix`.
    func list(prefix: String) async throws -> [DriveFile] {
        let safe = prefix.replacingOccurrences(of: "'", with: "").replacingOccurrences(of: "\\", with: "")
        let query = "name contains '\(safe)' and trashed = false"
        var files: [DriveFile] = []
        var pageToken: String?
        repeat {
            var items: [(String, String)] = [
                ("spaces", "appDataFolder"), ("pageSize", "200"),
                ("fields", "nextPageToken,files(id,name,modifiedTime)"), ("q", query),
            ]
            if let pageToken { items.append(("pageToken", pageToken)) }
            let page = object(try await send(request("\(Drive.api)/files", query: items)))
            for entry in page["files"] as? [[String: Any]] ?? [] {
                if let file = file(entry), file.name.hasPrefix(prefix) { files.append(file) }
            }
            pageToken = (page["nextPageToken"] as? String).flatMap { $0.isEmpty ? nil : $0 }
        } while pageToken != nil
        return files
    }

    func download(_ id: String) async throws -> Data {
        try await send(request("\(Drive.api)/files/\(pathComponent(id))", query: [("alt", "media")]))
    }

    /// Creates `name`, or overwrites the file `existing` in place.
    func upload(name: String, existing: String?, bytes: Data) async throws -> DriveFile {
        let fields = ("fields", "id,name,modifiedTime")
        let data: Data
        if let existing {
            var patch = request("\(Drive.upload)/files/\(pathComponent(existing))", query: [("uploadType", "media"), fields], method: "PATCH")
            patch.setValue("application/octet-stream", forHTTPHeaderField: "Content-Type")
            data = try await send(patch, body: bytes)
        } else {
            let boundary = "keycove-" + (0..<16).map { _ in String(format: "%02x", UInt8.random(in: 0...255)) }.joined()
            let metadata = try JSONSerialization.data(withJSONObject: ["name": name, "parents": ["appDataFolder"]])
            var body = Data()
            body.append(Data("--\(boundary)\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n".utf8))
            body.append(metadata)
            body.append(Data("\r\n--\(boundary)\r\nContent-Type: application/octet-stream\r\n\r\n".utf8))
            body.append(bytes)
            body.append(Data("\r\n--\(boundary)--\r\n".utf8))
            var post = request("\(Drive.upload)/files", query: [("uploadType", "multipart"), fields], method: "POST")
            post.setValue("multipart/related; boundary=\(boundary)", forHTTPHeaderField: "Content-Type")
            data = try await send(post, body: body)
        }
        guard let uploaded = file(object(data)) else { throw DriveError(status: 0, message: "Drive sent no file") }
        return uploaded
    }

    /// Deletes a file of the app folder for good.
    func delete(_ id: String) async throws {
        _ = try await send(request("\(Drive.api)/files/\(pathComponent(id))", method: "DELETE"))
    }
}

/// "2024-05-01T10:20:30.123Z" as milliseconds since 1970, or nil.
func driveTime(_ iso: String) -> Int64? {
    let fractional = ISO8601DateFormatter()
    fractional.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    let plain = ISO8601DateFormatter()
    plain.formatOptions = [.withInternetDateTime]
    guard let date = fractional.date(from: iso) ?? plain.date(from: iso) else { return nil }
    return Int64(date.timeIntervalSince1970 * 1000)
}
