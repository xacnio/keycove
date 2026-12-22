// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import Foundation

/// Time since the phone started, asleep or not. Setting the date doesn't move it, so limits that keep
/// the vault closed count on it.
enum Elapsed {
    static var nanoseconds: UInt64 { clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) }

    static var seconds: TimeInterval { TimeInterval(nanoseconds) / 1_000_000_000 }

    /// This start of the phone; empty where the system doesn't tell.
    static let boot: String = {
        var size = 0
        guard sysctlbyname("kern.bootsessionuuid", nil, &size, nil, 0) == 0, size > 1 else { return "" }
        var text = [CChar](repeating: 0, count: size)
        guard sysctlbyname("kern.bootsessionuuid", &text, &size, nil, 0) == 0 else { return "" }
        return String(cString: text)
    }()
}
