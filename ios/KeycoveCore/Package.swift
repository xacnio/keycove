// swift-tools-version:5.9
// Copyright (C) 2026 Alperen Çetin (xacnio)
// SPDX-License-Identifier: LicenseRef-PolyForm-Strict-1.0.0

import PackageDescription

// The Rust vault (crates/keycove-mobile) as a Swift module. scripts/ios-rust.sh generates the
// untracked keycove_mobile.swift and keycove_mobileFFI.xcframework. Called by module name
// (KeycoveCore.items()) so screen members named items or lock never clash.
let package = Package(
    name: "KeycoveCore",
    platforms: [.iOS(.v15)],
    products: [
        .library(name: "KeycoveCore", targets: ["KeycoveCore"]),
    ],
    targets: [
        .binaryTarget(name: "keycove_mobileFFI", path: "keycove_mobileFFI.xcframework"),
        .target(
            name: "KeycoveCore",
            dependencies: ["keycove_mobileFFI"],
            path: "Sources/KeycoveCore",
            linkerSettings: [.linkedLibrary("c++")]
        ),
    ]
)
