// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "jetty-kit",
    products: [
        .library(name: "JettyKit", targets: ["JettyKit"]),
        .library(name: "JettyCleats", targets: ["JettyCleats"]),
    ],
    targets: [
        .target(name: "JettyCore"),
        .target(name: "JettyKit", dependencies: ["JettyCore"]),
        // The module JettyCleats is kept in the folder Sources/Cleats.
        .target(name: "JettyCleats", path: "Sources/Cleats"),
        .testTarget(name: "JettyKitTests", dependencies: ["JettyKit"]),
    ]
)
