// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "CCOverlayUI",
    platforms: [
        .macOS("15.0"),
    ],
    products: [
        .library(
            name: "CCOverlayUI",
            type: .dynamic,
            targets: ["CCOverlayUI"]
        ),
    ],
    targets: [
        .target(
            name: "CCOverlayBridgeC",
            publicHeadersPath: "include"
        ),
        .target(
            name: "CCOverlayUI",
            dependencies: ["CCOverlayBridgeC"],
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("QuartzCore"),
                .linkedFramework("Metal"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("Foundation"),
            ]
        ),
        // The small program that searches for icons (M22), apart from the plugin: only it goes online.
        .executableTarget(name: "CCIconSearch"),
        // Draws every part and panel into a folder and checks them. Never shipped. The panels are compiled in through a
        // link to their folder, so the library exports nothing for it.
        .executableTarget(
            name: "CCOverlayGallery",
            dependencies: ["CCOverlayBridgeC"],
            // Says that it was built for macOS 27, as PowerPoint does. By that macOS chooses the looks of its own parts.
            linkerSettings: [.unsafeFlags(["-platform_version", "macos", "15.0", "27.0"].flatMap { ["-Xlinker", $0] })]
        ),
    ]
)
