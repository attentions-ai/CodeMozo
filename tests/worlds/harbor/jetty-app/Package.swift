// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "jetty-app",
    dependencies: [.package(path: "../jetty-kit")],
    targets: [
        .executableTarget(
            name: "JettyApp",
            dependencies: [
                .product(name: "JettyKit", package: "jetty-kit"),
                .product(name: "JettyCleats", package: "jetty-kit"),
            ]
        ),
    ]
)
