// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation
import KeycoveCore
import MetricKit

/// Crashes and freezes iOS tells the app about at its next start, for the problem log. They stay on
/// the device. Only numbers and binary names are taken, never the exception's text.
final class CrashReports: NSObject, MXMetricManagerSubscriber {
    static let shared = CrashReports()
    private static let frames = 20

    func start() {
        MXMetricManager.shared.add(self)
    }

    func didReceive(_ payloads: [MXDiagnosticPayload]) {
        for payload in payloads {
            for crash in payload.crashDiagnostics ?? [] {
                var parts = ["build:\(crash.metaData.applicationBuildVersion)"]
                if let signal = crash.signal { parts.append("signal:\(signal)") }
                if let type = crash.exceptionType { parts.append("type:\(type)") }
                if let code = crash.exceptionCode { parts.append("code:\(code)") }
                parts += Self.stack(crash.callStackTree)
                KeycoveCore.noteCrash(area: "app", frames: parts.joined(separator: ","))
            }
            for hang in payload.hangDiagnostics ?? [] {
                let seconds = Int(hang.hangDuration.converted(to: .seconds).value.rounded())
                let parts = ["seconds:\(seconds)"] + Self.stack(hang.callStackTree).prefix(4)
                Problems.note("app", "not-responding", code: parts.joined(separator: ","))
            }
        }
    }

    /// The failing thread as `Keycove+1234` (the offset a dSYM turns into a line).
    private static func stack(_ tree: MXCallStackTree) -> [String] {
        guard let json = try? JSONSerialization.jsonObject(with: tree.jsonRepresentation()) as? [String: Any],
              let stacks = json["callStacks"] as? [[String: Any]],
              let stack = stacks.first(where: { $0["threadAttributed"] as? Bool == true }) ?? stacks.first
        else { return [] }
        var found: [String] = []
        var next = (stack["callStackRootFrames"] as? [[String: Any]])?.first
        while let frame = next, found.count < frames {
            let name = frame["binaryName"] as? String ?? "?"
            let offset = frame["offsetIntoBinaryTextSegment"] as? Int ?? 0
            found.append("\(name)+\(offset)")
            next = (frame["subFrames"] as? [[String: Any]])?.first
        }
        return found
    }
}
