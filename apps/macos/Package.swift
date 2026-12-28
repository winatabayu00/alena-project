// swift-tools-version:5.10
import Foundation
import PackageDescription

// ONNX Runtime (MIT) for Smart Turn: the static library that `cargo build` already fetches, pinned
// with sherpa-onnx for the voice worker. Build the Rust workspace first. Apple Silicon only.
let onnx = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent(
    "../../target/sherpa-onnx-prebuilt/sherpa-onnx-v1.13.8-osx-arm64-static-lib/lib").standardizedFileURL.path

// Builds with the Command Line Tools alone. SwiftUI macros (@State, @Observable,
// #Preview) need Xcode, so views keep local state in `Box` objects instead.
let package = Package(
    name: "Alena",
    platforms: [.macOS(.v14), .iOS(.v17)],
    products: [.library(name: "AlenaKit", targets: ["AlenaKit"]), .library(name: "COnnx", targets: ["COnnx"])],
    targets: [
        .target(name: "AlenaKit"),
        .target(name: "COnnx", exclude: ["ort/LICENSE"], cSettings: [.headerSearchPath("ort")],
                linkerSettings: [.unsafeFlags(["-L\(onnx)"]), .linkedLibrary("onnxruntime"), .linkedLibrary("c++"), .linkedFramework("Foundation")]),
        .executableTarget(name: "Alena", dependencies: ["AlenaKit", "COnnx"]),
        .testTarget(name: "AlenaTests", dependencies: ["Alena", "AlenaKit"], exclude: ["Fixtures"]),
    ]
)
