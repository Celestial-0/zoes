// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "AnywhereNotch",
    platforms: [.macOS(.v13)],
    products: [
        .executable(name: "anywhere-notch", targets: ["AnywhereNotch"]),
    ],
    targets: [
        .executableTarget(name: "AnywhereNotch"),
        .target(name: "ZoesUpdate", exclude: ["UpdateOverlay.swift"]),
        .testTarget(name: "ZoesUpdateTests", dependencies: ["ZoesUpdate"]),
        .testTarget(name: "AnywhereNotchTests", dependencies: ["AnywhereNotch"]),
    ]
)
