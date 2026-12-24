// swift-tools-version: 5.9
import PackageDescription
let package = Package(name: "PlusTune", platforms: [.macOS(.v13)], products: [.executable(name: "PlusTune", targets: ["PlusTune"])], targets: [.executableTarget(name: "PlusTune")])
