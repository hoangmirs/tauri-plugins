// swift-tools-version:5.9

import PackageDescription

let package = Package(
  name: "tauri-plugin-revenuecat-native",
  platforms: [
    .iOS(.v15)
  ],
  products: [
    .library(
      name: "tauri-plugin-revenuecat-native",
      type: .static,
      targets: ["tauri-plugin-revenuecat-native"])
  ],
  dependencies: [
    .package(name: "Tauri", path: "../.tauri/tauri-api"),
    // Exact, and the same as Android's and the web's: RevenueCat changes this
    // layer between minor versions, and it ships all three together.
    .package(url: "https://github.com/RevenueCat/purchases-hybrid-common", exact: "22.3.0"),
  ],
  targets: [
    .target(
      name: "tauri-plugin-revenuecat-native",
      dependencies: [
        .byName(name: "Tauri"),
        .product(name: "PurchasesHybridCommon", package: "purchases-hybrid-common"),
        .product(name: "PurchasesHybridCommonUI", package: "purchases-hybrid-common"),
      ],
      path: "Sources")
  ]
)
