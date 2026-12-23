// swift-tools-version: 6.0
import PackageDescription
let package = Package(name: "Momentum", platforms: [.macOS(.v14)], targets: [
    .target(name: "LoomUI", swiftSettings: [.swiftLanguageMode(.v5)]),
    .testTarget(name: "LoomUIPortableTests", dependencies: ["LoomUI"], swiftSettings: [.swiftLanguageMode(.v5)]),
])
