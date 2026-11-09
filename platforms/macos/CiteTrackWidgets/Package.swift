// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "CiteTrackWidgets",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .library(name: "CiteTrackWidgetKit", targets: ["CiteTrackWidgetKit"])
    ],
    targets: [
        // Reusable widget model + views. No @main: linkable from tests and the appex.
        .target(
            name: "CiteTrackWidgetKit",
            path: "Sources/CiteTrackWidgets"
        ),
        // The WidgetKit extension entry point (@main). Built into the .appex.
        .executableTarget(
            name: "CiteTrackWidgetExtension",
            dependencies: ["CiteTrackWidgetKit"],
            path: "Sources/CiteTrackWidgetExtension"
        ),
        .testTarget(
            name: "CiteTrackWidgetKitTests",
            dependencies: ["CiteTrackWidgetKit"],
            path: "Tests/CiteTrackWidgetsTests"
        )
    ]
)
