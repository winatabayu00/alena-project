// swift-tools-version:5.10
import PackageDescription

// Builds with the Command Line Tools alone. SwiftUI macros (@State, @Observable,
// #Preview) need Xcode, so views keep local state in `Box` objects instead.
let package = Package(
    name: "Alena",
    platforms: [.macOS(.v14), .iOS(.v17)],
    products: [.library(name: "AlenaKit", targets: ["AlenaKit"])],
    targets: [
        .target(name: "AlenaKit"),
        .executableTarget(name: "Alena", dependencies: ["AlenaKit"]),
        .testTarget(name: "AlenaTests", dependencies: ["Alena", "AlenaKit"]),
    ]
)
