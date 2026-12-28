// swift-tools-version:5.9

import PackageDescription

// `build.rs` copies this file, `Bridge.swift` and `ios/Sources/Calls.swift`
// into its output folder and builds them there.
let package = Package(
  name: "RevenueCatNativeMac",
  platforms: [
    .macOS(.v12)
  ],
  products: [
    .library(name: "RevenueCatNativeMac", type: .static, targets: ["RevenueCatNativeMac"])
  ],
  dependencies: [
    // The same version as `ios/Package.swift`.
    .package(url: "https://github.com/RevenueCat/purchases-hybrid-common", exact: "22.3.0")
  ],
  targets: [
    .target(
      name: "RevenueCatNativeMac",
      dependencies: [
        .product(name: "PurchasesHybridCommon", package: "purchases-hybrid-common")
      ],
      path: "Sources")
  ]
)
