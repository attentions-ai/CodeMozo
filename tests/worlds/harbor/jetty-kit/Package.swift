// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "jetty-kit",
    products: [.library(name: "JettyKit", targets: ["JettyKit"])],
    targets: [
        .target(name: "JettyCore"),
        .target(name: "JettyKit", dependencies: ["JettyCore"]),
        .testTarget(name: "JettyKitTests", dependencies: ["JettyKit"]),
    ]
)
