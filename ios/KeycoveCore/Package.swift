// swift-tools-version:5.9
import PackageDescription

// The Rust vault (crates/keycove-mobile) as a Swift module. scripts/ios-rust.sh writes the two things
// this needs and that are not in git: keycove_mobile.swift (UniFFI) next to Placeholder.swift, and the
// compiled library as keycove_mobileFFI.xcframework.
//
// The app calls the vault by module name, `KeycoveCore.items()`, so a screen's own `items` or `lock`
// never gets in the way.
let package = Package(
    name: "KeycoveCore",
    platforms: [.iOS(.v17)],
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
