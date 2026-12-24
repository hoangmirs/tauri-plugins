import Foundation
import PurchasesHybridCommon
import RevenueCat

// Every SDK call that iOS and macOS share. `Screens.swift` holds the hosted
// screens, which only iOS has.

struct CallError: Error {
  let code: String
  let message: String

  static func badArgs(_ message: String) -> CallError {
    CallError(code: "BAD_ARGS", message: message)
  }

  static func unsupported(_ message: String) -> CallError {
    CallError(code: "UNSUPPORTED_PLATFORM", message: message)
  }
}

/// The answer to one call: the first `ok` or `fail` counts. A reply the SDK
/// drops without an answer fails, so the page never waits forever.
final class Reply: @unchecked Sendable {
  private let lock = NSLock()
  private var send: (([String: Any]) -> Void)?

  init(_ send: @escaping ([String: Any]) -> Void) {
    self.send = send
  }

  deinit {
    fail("NO_ANSWER", "The call ended without an answer")
  }

  func ok(_ value: Any? = nil) {
    answer(["ok": clean(value)])
  }

  func fail(_ code: String, _ message: String, _ info: [String: Any]? = nil) {
    answer(["error": ["code": code, "message": message, "info": clean(info)]])
  }

  func fail(_ error: ErrorContainer) {
    fail(String(error.code), error.message, error.info)
  }

  func fail(_ error: Error) {
    if let error = error as? CallError {
      fail(error.code, error.message)
    } else {
      fail("CALL_FAILED", error.localizedDescription)
    }
  }

  private func answer(_ envelope: [String: Any]) {
    lock.lock()
    let send = self.send
    self.send = nil
    lock.unlock()
    send?(envelope)
  }
}

private let dates = ISO8601DateFormatter()

/// JSON from what the SDK gives. `JSONSerialization` raises an exception on a
/// value it does not know, which Swift cannot catch.
func clean(_ value: Any?) -> Any {
  guard let value else { return NSNull() }
  // Bridging also turns an empty optional inside `Any` into `NSNull`.
  switch value as AnyObject {
  case let map as NSDictionary:
    var out: [String: Any] = [:]
    for (key, item) in map { out[String(describing: key)] = clean(item) }
    return out
  case let list as NSArray:
    return list.map { clean($0) }
  case let number as NSNumber:
    return number.doubleValue.isFinite ? number : NSNull()
  case let date as NSDate:
    return dates.string(from: date as Date)
  case let url as NSURL:
    return url.absoluteString ?? NSNull()
  case let text as NSString:
    return text
  case is NSNull:
    return NSNull()
  default:
    return String(describing: value)
  }
}

struct Args {
  let all: [String: Any]

  init(_ all: [String: Any]) {
    self.all = all
  }

  init(json: String) {
    let parsed = try? JSONSerialization.jsonObject(with: Data(json.utf8))
    all = parsed as? [String: Any] ?? [:]
  }

  func text(_ key: String) -> String? { all[key] as? String }
  func flag(_ key: String) -> Bool? { all[key] as? Bool }
  func object(_ key: String) -> [String: Any]? { all[key] as? [String: Any] }

  func need(_ key: String) throws -> String {
    guard let value = text(key) else { throw CallError.badArgs("\(key) must be a string") }
    return value
  }

  func needObject(_ key: String) throws -> [String: Any] {
    guard let value = object(key) else { throw CallError.badArgs("\(key) must be an object") }
    return value
  }

  func needTexts(_ key: String) throws -> [String] {
    guard let value = all[key] as? [String] else {
      throw CallError.badArgs("\(key) must be a list of strings")
    }
    return value
  }

  /// The `field` string of the object at `key`, such as a product's id.
  func need(_ key: String, _ field: String) throws -> String {
    guard let value = try needObject(key)[field] as? String else {
      throw CallError.badArgs("\(key) has no \(field)")
    }
    return value
  }

  /// The arguments without their nulls, which the SDK's own maps never hold.
  var dense: [String: Any] {
    all.filter { !($0.value is NSNull) }
  }
}

final class Calls: NSObject {
  static let shared = Calls()

  /// Set once, before the first call.
  var emit: (String, [String: Any]) -> Void = { _, _ in }

  /// One at a time, in the order the page called, as on the phones.
  private let queue = DispatchQueue(label: "dev.hoangmirs.revenuecat")
  private var promoted: [String: StartPurchaseBlock] = [:]

  /// These work before `configure`.
  private static let early: Set<String> = [
    "configure", "isConfigured", "canMakePayments", "parseAsWebPurchaseRedemption", "setLogHandler",
    "setLogLevel", "setProxyURL", "setSimulatesAskToBuyInSandbox",
  ]

  /// Each one sets a customer attribute from the argument of the same name.
  private static let attributes: [String: (key: String, set: (String?) -> Void)] = [
    "setEmail": ("email", { CommonFunctionality.setEmail($0) }),
    "setPhoneNumber": ("phoneNumber", { CommonFunctionality.setPhoneNumber($0) }),
    "setDisplayName": ("displayName", { CommonFunctionality.setDisplayName($0) }),
    "setPushToken": ("pushToken", { CommonFunctionality.setPushToken($0) }),
    "setAdjustID": ("adjustID", { CommonFunctionality.setAdjustID($0) }),
    "setAirbridgeDeviceID": (
      "airbridgeDeviceID", { CommonFunctionality.setAirbridgeDeviceID($0) }
    ),
    "setAirshipChannelID": ("airshipChannelID", { CommonFunctionality.setAirshipChannelID($0) }),
    "setAppsflyerID": ("appsflyerID", { CommonFunctionality.setAppsflyerID($0) }),
    "setCleverTapID": ("cleverTapID", { CommonFunctionality.setCleverTapID($0) }),
    "setFBAnonymousID": ("fbAnonymousID", { CommonFunctionality.setFBAnonymousID($0) }),
    "setFirebaseAppInstanceID": (
      "firebaseAppInstanceID", { CommonFunctionality.setFirebaseAppInstanceID($0) }
    ),
    "setKochavaDeviceID": ("kochavaDeviceID", { CommonFunctionality.setKochavaDeviceID($0) }),
    "setMixpanelDistinctID": (
      "mixpanelDistinctID", { CommonFunctionality.setMixpanelDistinctID($0) }
    ),
    "setMparticleID": ("mparticleID", { CommonFunctionality.setMparticleID($0) }),
    "setOnesignalID": ("onesignalID", { CommonFunctionality.setOnesignalID($0) }),
    "setOnesignalUserID": ("onesignalUserID", { CommonFunctionality.setOnesignalUserID($0) }),
    "setPostHogUserID": ("postHogUserID", { CommonFunctionality.setPostHogUserID($0) }),
    "setSingularDeviceID": ("singularDeviceID", { CommonFunctionality.setSingularDeviceID($0) }),
    "setTenjinAnalyticsInstallationID": (
      "tenjinAnalyticsInstallationID",
      { CommonFunctionality.setTenjinAnalyticsInstallationID($0) }
    ),
    "setMediaSource": ("mediaSource", { CommonFunctionality.setMediaSource($0) }),
    "setCampaign": ("campaign", { CommonFunctionality.setCampaign($0) }),
    "setAdGroup": ("adGroup", { CommonFunctionality.setAdGroup($0) }),
    "setAd": ("ad", { CommonFunctionality.setAd($0) }),
    "setKeyword": ("keyword", { CommonFunctionality.setKeyword($0) }),
    "setCreative": ("creative", { CommonFunctionality.setCreative($0) }),
  ]

  private static let adEvents: [String: ([String: Any]) -> Void] = [
    "trackAdDisplayed": { CommonFunctionality.trackAdDisplayed($0) },
    "trackAdOpened": { CommonFunctionality.trackAdOpened($0) },
    "trackAdRevenue": { CommonFunctionality.trackAdRevenue($0) },
    "trackAdLoaded": { CommonFunctionality.trackAdLoaded($0) },
    "trackAdFailedToLoad": { CommonFunctionality.trackAdFailedToLoad($0) },
    "trackAdRewardEarnedUnverified": { CommonFunctionality.trackAdRewardEarnedUnverified($0) },
    "trackRewardedAdPromptShown": { CommonFunctionality.trackRewardedAdPromptShown($0) },
    "trackRewardedAdPromptAccepted": { CommonFunctionality.trackRewardedAdPromptAccepted($0) },
  ]

  func run(_ method: String, _ args: Args, _ reply: Reply) {
    queue.async {
      guard Purchases.isConfigured || Self.early.contains(method) else {
        return reply.fail("NOT_CONFIGURED", "Call configure before \(method)")
      }
      do {
        if let attribute = Self.attributes[method] {
          attribute.set(args.text(attribute.key))
          reply.ok()
        } else if let track = Self.adEvents[method] {
          track(args.dense)
          reply.ok()
        } else {
          try self.route(method, args, reply)
        }
      } catch {
        reply.fail(error)
      }
    }
  }

  private func route(_ method: String, _ args: Args, _ reply: Reply) throws {
    typealias SDK = CommonFunctionality
    switch method {
    case "configure":
      try configure(args)
      reply.ok()
    case "isConfigured":
      reply.ok(["isConfigured": Purchases.isConfigured])
    case "setLogLevel":
      SDK.setLogLevel(try args.need("level"))
      reply.ok()
    case "setLogHandler":
      SDK.setLogHander { [weak self] in self?.emit("log", $0) }
      reply.ok()
    case "setProxyURL":
      SDK.proxyURLString = args.text("url")
      reply.ok()
    case "setSimulatesAskToBuyInSandbox":
      SDK.simulatesAskToBuyInSandbox = args.flag("simulatesAskToBuyInSandbox") ?? false
      reply.ok()
    case "canMakePayments":
      reply.ok(["canMakePayments": SDK.canMakePaymentsWithFeatures([])])

    case "getCustomerInfo":
      SDK.customerInfo(completion: answer(reply, in: "customerInfo"))
    case "invalidateCustomerInfoCache":
      SDK.invalidateCustomerInfoCache()
      reply.ok()
    case "getAppUserID":
      reply.ok(["appUserID": SDK.appUserID])
    case "isAnonymous":
      reply.ok(["isAnonymous": SDK.isAnonymous])
    case "logIn":
      SDK.logIn(appUserID: try args.need("appUserID"), completion: answer(reply))
    case "logOut":
      SDK.logOut(completion: answer(reply, in: "customerInfo"))
    case "logInWithIdentity":
      SDK.logIn(identity: args.dense, completion: answer(reply, in: "customerInfo"))
    case "getCurrentAccessToken":
      reply.ok(["accessToken": clean(SDK.currentAccessToken)])
    case "setAuthenticationListener":
      SDK.setAuthenticationListener(
        onError: { [weak self] in self?.emit("authenticationError", ["error": clean($0.info)]) },
        onAccessTokenUpdated: { [weak self] in
          self?.emit("accessTokenUpdated", ["accessToken": clean($0)])
        })
      reply.ok()
    case "removeAuthenticationListener":
      SDK.removeAuthenticationListener()
      reply.ok()

    case "getOfferings":
      SDK.getOfferings(completion: answer(reply))
    case "getCurrentOfferingForPlacement":
      SDK.getCurrentOffering(
        forPlacement: try args.need("placementIdentifier"),
        completion: answer(reply, nullable: true))
    case "syncAttributesAndOfferingsIfNeeded":
      SDK.syncAttributesAndOfferingsIfNeeded(completion: answer(reply))
    case "getProducts":
      SDK.getProductInfo(try args.needTexts("productIdentifiers")) { reply.ok(["products": $0]) }
    case "getStorefront":
      SDK.getStorefront { storefront in
        guard let storefront else {
          return reply.fail("NO_STOREFRONT", "The store gives no storefront for this account")
        }
        reply.ok(storefront)
      }
    case "checkTrialOrIntroductoryPriceEligibility":
      SDK.checkTrialOrIntroductoryPriceEligibility(for: try args.needTexts("productIdentifiers")) {
        reply.ok($0)
      }

    case "purchasePackage":
      try purchasePackage(args, timestamp: nil, reply)
    case "purchaseDiscountedPackage":
      try purchasePackage(args, timestamp: try timestamp(args), reply)
    case "purchaseStoreProduct":
      SDK.purchase(
        product: try args.need("product", "identifier"), signedDiscountTimestamp: nil,
        completion: answer(reply))
    case "purchaseDiscountedProduct":
      SDK.purchase(
        product: try args.need("product", "identifier"),
        signedDiscountTimestamp: try timestamp(args), completion: answer(reply))
    case "getPromotionalOffer":
      SDK.promotionalOffer(
        for: try args.need("product", "identifier"),
        discountIdentifier: try args.need("discount", "identifier"), completion: answer(reply))
    case "startPromotedPurchase":
      guard let start = promoted.removeValue(forKey: try args.need("callId")) else {
        throw CallError.badArgs("No promoted purchase waits under this callId")
      }
      SDK.makeDeferredPurchase(start, completion: answer(reply))
    case "getEligibleWinBackOffersForProduct":
      try winBackOffers(for: try args.need("product", "identifier"), reply)
    case "getEligibleWinBackOffersForPackage":
      let product = Args(try args.needObject("aPackage"))
      try winBackOffers(for: try product.need("product", "identifier"), reply)
    case "purchaseProductWithWinBackOffer", "purchasePackageWithWinBackOffer":
      try purchaseWinBack(args, reply)
    case "restorePurchases":
      SDK.restorePurchases(completion: answer(reply, in: "customerInfo"))
    case "syncPurchases":
      SDK.syncPurchases(completion: answer(reply, in: "customerInfo"))
    case "recordPurchase":
      SDK.recordPurchase(
        productID: try args.need("productID"), completion: answer(reply, in: "transaction"))

    case "showManageSubscriptions":
      SDK.showManageSubscriptions { error in
        if let error { reply.fail(error) } else { reply.ok() }
      }

    case "getVirtualCurrencies":
      SDK.getVirtualCurrencies(completion: answer(reply, in: "virtualCurrencies"))
    case "getCachedVirtualCurrencies":
      reply.ok(["cachedVirtualCurrencies": clean(SDK.getCachedVirtualCurrencies())])
    case "invalidateVirtualCurrenciesCache":
      SDK.invalidateVirtualCurrenciesCache()
      reply.ok()
    case "spendVirtualCurrencies":
      SDK.spendVirtualCurrencies(
        amounts: try args.needObject("amounts"), reference: args.text("reference"),
        completion: answer(reply, in: "virtualCurrencies"))

    case "parseAsWebPurchaseRedemption":
      let url = try args.need("urlString")
      let found = SDK.isWebPurchaseRedemptionURL(urlString: url)
      reply.ok(["webPurchaseRedemption": clean(found ? ["redemptionLink": url] : nil)])
    case "redeemWebPurchase":
      SDK.redeemWebPurchase(
        urlString: try args.need("webPurchaseRedemption", "redemptionLink"),
        completion: answer(reply))

    case "setAttributes":
      SDK.setAttributes(args.all)
      reply.ok()
    case "getAttributes":
      reply.ok(["attributes": SDK.getAttributesForCurrentUser()])
    case "setAppsFlyerConversionData":
      SDK.setAppsFlyerConversionData(args.object("data"))
      reply.ok()
    case "setAppstackAttributionParams":
      SDK.setAppstackAttributionParams(try args.needObject("data"), completion: answer(reply))
    case "collectDeviceIdentifiers":
      SDK.collectDeviceIdentifiers()
      reply.ok()
    case "enableAdServicesAttributionTokenCollection":
      SDK.enableAdServicesAttributionTokenCollection()
      reply.ok()

    case "overridePreferredUILocale":
      SDK.overridePreferredLocale(args.text("locale"))
      reply.ok()
    case "trackCustomPaywallImpression":
      SDK.trackCustomPaywallImpression(args.dense)
      reply.ok()
    case "setAdTrackingEnabled":
      SDK.adTrackingEnabled = args.flag("enabled") ?? false
      reply.ok()
    case "isAdTrackingEnabled":
      reply.ok(["enabled": SDK.adTrackingEnabled])
    case "getAdRewards":
      SDK.getAdRewards(
        adUnitId: try args.need("adUnitId"), completion: answer(reply, nullable: true))
    case "generateRewardVerificationToken":
      reply.ok(SDK.generateRewardVerificationToken(impressionId: try args.need("impressionId")))
    case "pollRewardVerification":
      SDK.pollRewardVerification(
        clientTransactionId: try args.need("clientTransactionId"),
        trackingMetadata: args.object("trackingMetadata"), completion: answer(reply))

    case "purchaseSubscriptionOption":
      throw CallError.unsupported("Subscription options need Google Play")
    case "syncAmazonPurchase":
      throw CallError.unsupported("syncAmazonPurchase needs the Amazon Appstore")

    default:
      #if os(iOS)
        try Screens.shared.route(method, args, reply)
      #else
        throw Self.iosOnly.contains(method)
          ? CallError.unsupported("\(method) does not work on macOS")
          : CallError(code: "UNKNOWN_METHOD", message: "No method \(method)")
      #endif
    }
  }

  #if !os(iOS)
    /// What `Screens.swift` answers on iOS.
    private static let iosOnly: Set<String> = [
      "presentPaywall", "presentPaywallIfNeeded", "presentCustomerCenter", "checkpoint",
      "completePaywallPresentation", "resolveErrorDialog", "detachPaywallPresenter",
      "detachErrorDialogFactory", "resumePurchaseInitiated", "resumePurchaseLogicPurchase",
      "resumePurchaseLogicRestore", "presentCodeRedemptionSheet", "showInAppMessages",
      "beginRefundRequestForActiveEntitlement", "beginRefundRequestForEntitlement",
      "beginRefundRequestForProduct",
    ]
  #endif

  private func configure(_ args: Args) throws {
    let suite = args.text("userDefaultsSuiteName")
    // The SDK stops the app on a suite it cannot open.
    if let suite, UserDefaults(suiteName: suite) == nil {
      throw CallError.badArgs("No UserDefaults suite can open under \(suite)")
    }
    let completedBy = args.object("purchasesAreCompletedBy")
    let storeKit = completedBy?["storeKitVersion"] as? String ?? args.text("storeKitVersion")
    let testStore = args.object("dangerousSettings")?["forceAllowTestStoreInReleaseBuilds"] as? Bool
    let purchases = Purchases.configure(
      apiKey: try args.need("apiKey"),
      appUserID: args.text("appUserID"),
      purchasesAreCompletedBy: args.text("purchasesAreCompletedBy")
        ?? completedBy?["type"] as? String,
      userDefaultsSuiteName: suite,
      platformFlavor: "tauri",
      platformFlavorVersion: args.text("pluginVersion"),
      storeKitVersion: storeKit ?? "DEFAULT",
      dangerousSettings: DangerousSettings(
        autoSyncPurchases: true, forceAllowTestStoreInReleaseBuilds: testStore ?? false),
      shouldShowInAppMessagesAutomatically: args.flag("shouldShowInAppMessagesAutomatically")
        ?? true,
      verificationMode: args.text("entitlementVerificationMode"),
      diagnosticsEnabled: args.flag("diagnosticsEnabled") ?? false,
      automaticDeviceIdentifierCollectionEnabled: args.flag(
        "automaticDeviceIdentifierCollectionEnabled"
      ).map { NSNumber(value: $0) },
      preferredLocale: args.text("preferredUILocaleOverride"),
      useExternalPurchaseCustomLinks: args.flag("useExternalPurchaseCustomLinks") ?? false,
      enableExternalPurchasesInSimulator: args.flag("enableExternalPurchasesInSimulator") ?? true,
      iamEnabled: args.flag("iamEnabled") ?? false,
      keychainAccessGroup: args.text("keychainAccessGroup"),
      deviceIdentifierCollectionMode: args.text("deviceIdentifierCollectionMode"),
      adTrackingEnabled: args.flag("adTrackingEnabled").map { NSNumber(value: $0) })
    purchases.delegate = self
  }

  private func timestamp(_ args: Args) throws -> String {
    guard let value = try args.needObject("discount")["timestamp"] as? Int else {
      throw CallError.badArgs("discount has no timestamp")
    }
    return String(value)
  }

  private func purchasePackage(_ args: Args, timestamp: String?, _ reply: Reply) throws {
    let package = Args(try args.needObject("aPackage"))
    CommonFunctionality.purchase(
      package: try package.need("identifier"),
      presentedOfferingContext: try package.needObject("presentedOfferingContext"),
      signedDiscountTimestamp: timestamp, completion: answer(reply))
  }

  private func winBackOffers(for product: String, _ reply: Reply) throws {
    guard #available(iOS 18.0, macOS 15.0, *) else {
      throw CallError.unsupported("Win-back offers need iOS 18 or macOS 15")
    }
    CommonFunctionality.eligibleWinBackOffers(for: product) { offers, error in
      if let error { return reply.fail(error) }
      reply.ok(["eligibleWinBackOffers": offers ?? []])
    }
  }

  private func purchaseWinBack(_ args: Args, _ reply: Reply) throws {
    guard #available(iOS 18.0, macOS 15.0, *) else {
      throw CallError.unsupported("Win-back offers need iOS 18 or macOS 15")
    }
    let offer = try args.need("winBackOffer", "identifier")
    if args.object("product") != nil {
      CommonFunctionality.purchase(
        product: try args.need("product", "identifier"), winBackOfferID: offer,
        completion: answer(reply))
    } else {
      let package = Args(try args.needObject("aPackage"))
      CommonFunctionality.purchase(
        package: try package.need("identifier"),
        presentedOfferingContext: try package.needObject("presentedOfferingContext"),
        winBackOfferID: offer, completion: answer(reply))
    }
  }

  /// The SDK's completion as an answer, under `key` when there is one.
  private func answer(
    _ reply: Reply, in key: String? = nil, nullable: Bool = false
  ) -> ([String: Any]?, ErrorContainer?) -> Void {
    return { value, error in
      if let error {
        reply.fail(error)
      } else if let value {
        reply.ok(key.map { [$0: value] } ?? value)
      } else if nullable {
        reply.ok()
      } else {
        reply.fail("NO_ANSWER", "The SDK gave no result and no error")
      }
    }
  }
}

extension Calls: PurchasesDelegate {
  func purchases(_ purchases: Purchases, receivedUpdated customerInfo: CustomerInfo) {
    let info = CommonFunctionality.encode(customerInfo: customerInfo)
    emit("customerInfoUpdated", ["customerInfo": clean(info)])
  }

  /// The user tapped a promoted purchase in the App Store. It starts when the
  /// page calls `startPromotedPurchase`, and never without it.
  func purchases(
    _ purchases: Purchases, readyForPromotedProduct product: StoreProduct,
    purchase startPurchase: @escaping StartPurchaseBlock
  ) {
    let id = UUID().uuidString
    queue.async {
      self.promoted[id] = startPurchase
      self.emit(
        "promotedProductReady",
        ["callId": id, "productIdentifier": product.productIdentifier])
    }
  }
}
