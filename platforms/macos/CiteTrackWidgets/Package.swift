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
        .target(
            name: "CiteTrackWidgetKit",
            path: "Sources/CiteTrackWidgets"
        ),
        .testTarget(
            name: "CiteTrackWidgetKitTests",
            dependencies: ["CiteTrackWidgetKit"],
            path: "Tests/CiteTrackWidgetsTests"
        )
    ]
)
