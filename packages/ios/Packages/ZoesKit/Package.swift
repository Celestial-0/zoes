// swift-tools-version: 6.2
import PackageDescription

let cmark: [Target.Dependency] = [
    .product(name: "cmark-gfm", package: "swift-cmark"),
    .product(name: "cmark-gfm-extensions", package: "swift-cmark"),
]

/// Each module, the modules it imports, and whether it has a test target.
let modules: [(name: String, deps: [Target.Dependency], tested: Bool)] = [
    ("Wire", [], true),
    ("Client", ["Wire"], true),
    ("Domain", [], true),
    ("ChatModel", ["Wire", "Domain"], true),
    ("MarkdownModel", cmark, true),
    ("Highlight", [], true),
    ("DiffModel", ["Wire"], true),
    ("ActivityModel", [], true),
    ("PushSupport", ["Wire"], true),
    ("Fixtures", ["Wire"], true),
    ("Stores", ["Wire", "Client", "Domain", "ChatModel", "DiffModel", "PushSupport", "ActivityModel"], true),
    ("DesignSystem", ["Domain"], true),
    ("FileIcons", [], true),
    ("MarkdownView", ["MarkdownModel", "Highlight", "DesignSystem"], true),
    ("CodeView", ["Highlight", "DiffModel", "DesignSystem"], true),
    ("AttachUI", ["Stores", "DesignSystem"], true),
    ("FeatureChat", ["Stores", "AttachUI", "ChatModel", "Wire", "MarkdownView", "CodeView", "DesignSystem", "Domain", "Fixtures"], true),
    ("FeatureSessions", ["Stores", "AttachUI", "DesignSystem", "Domain", "Fixtures"], true),
    ("FeatureGit", ["Stores", "Client", "CodeView", "DiffModel", "DesignSystem", "Domain", "Fixtures"], true),
    ("FeatureGitHub", ["Stores", "ChatModel", "MarkdownView", "DesignSystem", "Domain", "Fixtures"], true),
    ("FeatureFiles", ["Stores", "CodeView", "MarkdownView", "Highlight", "DesignSystem", "Domain", "Fixtures"], true),
    ("FeaturePairing", ["Stores", "Client", "DesignSystem", "Domain", "Fixtures"], true),
    ("FeatureSettings", ["Stores", "DesignSystem", "Domain", "Wire", "Client", "Fixtures"], true),
    ("AppShell", [
        "Stores", "Domain", "DesignSystem", "FileIcons", "FeatureChat", "FeatureSessions", "FeatureGit",
        "FeatureGitHub", "FeatureFiles", "FeaturePairing", "FeatureSettings", "Fixtures",
    ], true),
    ("LiveActivityUI", ["ActivityModel", "DesignSystem"], true),
    ("GalleryIndex", [
        "Fixtures", "DesignSystem", "AppShell", "Stores", "FeatureChat", "FeatureSessions", "FeatureGit", "FeatureGitHub",
        "FeatureFiles", "FeaturePairing", "FeatureSettings", "MarkdownView", "CodeView", "LiveActivityUI",
    ], false),
    ("BenchScenes", ["Client", "DesignSystem", "Domain", "FeatureChat", "FeatureFiles", "FeatureGit", "FeatureSessions", "Fixtures", "Stores", "Wire"], false),
]

let resources: [String: [Resource]] = ["FileIcons": [.copy("Resources/material")], "DesignSystem": [.copy("Resources/pixel"), .process("Resources/Brands.xcassets")]]

/// Test modules that talk to a pocketd stand-in on loopback.
let loopbackTested: Set = ["Client", "Stores"]

let executables: [(name: String, deps: [Target.Dependency])] = [
    ("zoes-probe", ["Wire", "Client", "Stores", "PushSupport"]),
    ("zoes-gallery", ["GalleryIndex", "DesignSystem"]),
    ("zoes-bench", [
        "Wire", "Fixtures", "MarkdownModel", "ChatModel", "DiffModel", "Highlight", "CodeView", "Domain", "Client", "Stores", "DesignSystem",
        "FeatureChat", "FeatureGit", "FeatureFiles", "BenchScenes",
    ]),
]

let package = Package(
    name: "ZoesKit",
    platforms: [.iOS(.v18), .macOS(.v14)],
    products: modules.map { .library(name: $0.name, targets: [$0.name]) },
    dependencies: [
        .package(url: "https://github.com/swiftlang/swift-cmark", branch: "gfm"),
    ],
    targets: modules.map { .target(name: $0.name, dependencies: $0.deps, resources: resources[$0.name]) }
        + [.target(name: "Loopback", dependencies: ["Wire"], path: "Tests/Loopback")]
        + modules.filter(\.tested).map {
            .testTarget(
                name: "\($0.name)Tests",
                dependencies: ($0.name == "Fixtures" ? ["Fixtures"] : [.byName(name: $0.name), "Fixtures"]) + (loopbackTested.contains($0.name) ? ["Loopback"] : []))
        }
        + executables.map { .executableTarget(name: $0.name, dependencies: $0.deps) },
    swiftLanguageModes: [.v6]
)
