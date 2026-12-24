import Foundation
import PurchasesHybridCommon
import PurchasesHybridCommonUI
import RevenueCatUI
import UIKit

// What only iOS has: RevenueCat's hosted screens, refunds, and the App Store's
// own sheets.

final class Screens: NSObject {
  static let shared = Screens()

  /// Made on the main thread, at the first paywall.
  private lazy var paywalls: PaywallProxy = {
    let proxy = PaywallProxy()
    proxy.delegate = self
    return proxy
  }()

  private lazy var customerCenter: CustomerCenterProxy = {
    let proxy = CustomerCenterProxy()
    proxy.delegate = self
    return proxy
  }()

  private func emit(_ event: String, _ data: [String: Any] = [:]) {
    Calls.shared.emit(event, clean(data) as? [String: Any] ?? [:])
  }

  func route(_ method: String, _ args: Args, _ reply: Reply) throws {
    typealias SDK = CommonFunctionality
    switch method {
    case "presentPaywall", "presentPaywallIfNeeded":
      try presentPaywall(args, ifNeeded: method == "presentPaywallIfNeeded", reply)
    case "presentCustomerCenter":
      try needResources(["RevenueCat_RevenueCatUI"])
      onMain(reply) { self.customerCenter.present { reply.ok() } }
    case "resumePurchaseInitiated":
      PaywallProxy.resumePurchasePackageInitiated(
        requestId: try args.need("requestId"), shouldProceed: args.flag("shouldProceed") ?? true)
      reply.ok()
    case "resumePurchaseLogicPurchase", "resumePurchaseLogicRestore":
      HybridPurchaseLogicBridge.resolveResult(
        requestId: try args.need("requestId"), resultString: try args.need("result"),
        errorMessage: args.object("error")?["message"] as? String)
      reply.ok()

    case "checkpoint":
      try checkpoint(args, reply)
    case "completePaywallPresentation":
      let id = try args.need("requestId")
      let result = args.text("result") ?? "NAVIGATED_BACK"
      Task { @MainActor in
        CheckpointProxy.completePaywallPresentation(requestId: id, result: result)
        reply.ok()
      }
    case "resolveErrorDialog":
      let id = try args.need("requestId")
      var outcome: [String: Any] = ["type": args.text("type") ?? "useDefault"]
      if let dialog = args.object("dialog") { outcome["dialog"] = dialog }
      Task { @MainActor [outcome] in
        CheckpointProxy.resolveErrorDialog(requestId: id, outcome: outcome)
        reply.ok()
      }
    case "detachPaywallPresenter":
      let id = try args.need("callId")
      let active = args.text("activeRequestId")
      Task { @MainActor in
        CheckpointProxy.detachCheckpoint(callId: id, activePaywallRequestId: active)
        reply.ok()
      }
    case "detachErrorDialogFactory":
      let id = try args.need("callId")
      Task { @MainActor in
        CheckpointProxy.cancelErrorDialogs(callId: id)
        reply.ok()
      }

    case "presentCodeRedemptionSheet":
      DispatchQueue.main.async {
        SDK.presentCodeRedemptionSheet()
        reply.ok()
      }
    case "showInAppMessages":
      guard #available(iOS 16.0, *) else {
        throw CallError.unsupported("App Store messages need iOS 16")
      }
      if let types = args.all["messageTypes"] as? [NSNumber] {
        SDK.showStoreMessages(forRawValues: Set(types)) { reply.ok() }
      } else {
        SDK.showStoreMessages { reply.ok() }
      }
    case "beginRefundRequestForActiveEntitlement":
      SDK.beginRefundRequestForActiveEntitlement(completion: refund(reply))
    case "beginRefundRequestForEntitlement":
      SDK.beginRefundRequest(
        entitlementId: try args.need("entitlementInfo", "identifier"), completion: refund(reply))
    case "beginRefundRequestForProduct":
      SDK.beginRefundRequest(
        productId: try args.need("storeProduct", "identifier"), completion: refund(reply))
    default:
      throw CallError(code: "UNKNOWN_METHOD", message: "No method \(method)")
    }
  }

  /// A Swift package's screens stop the app when their resource bundle is not
  /// in it, so this looks first. `build.rs` copies the bundles.
  private func needResources(_ names: [String]) throws {
    for name in names where Bundle.main.url(forResource: name, withExtension: "bundle") == nil {
      throw CallError(
        code: "MISSING_RESOURCES",
        message:
          "\(name).bundle is not in the app. Build the app with the Tauri CLI or its Xcode project")
    }
  }

  /// RevenueCat's own presenters do nothing, and answer nothing, when no scene
  /// is active.
  private func onMain(_ reply: Reply, _ present: @escaping () -> Void) {
    DispatchQueue.main.async {
      let active = UIApplication.shared.connectedScenes.contains {
        $0.activationState == .foregroundActive
      }
      guard active else {
        return reply.fail("NO_SCREEN", "The app is not in the foreground")
      }
      present()
    }
  }

  private func presentPaywall(_ args: Args, ifNeeded: Bool, _ reply: Reply) throws {
    try needResources(["RevenueCat_RevenueCatUI"])
    var options: [String: Any] = [
      "displayCloseButton": args.flag("displayCloseButton") ?? false,
      "shouldBlockTouchEvents": true,
    ]
    if ifNeeded {
      options["requiredEntitlementIdentifier"] = try args.need("requiredEntitlementIdentifier")
    }
    if args.flag("useFullScreenPresentation") == true {
      options["useFullScreenPresentation"] = true
    }
    if let variables = args.object("customVariables") {
      options[PaywallProxy.PaywallOptionsKeys.customVariables] = variables
    }
    if let offering = args.object("offering"), let id = offering["identifier"] as? String {
      options[PaywallProxy.PaywallOptionsKeys.offeringIdentifier] = id
      let packages = offering["availablePackages"] as? [[String: Any]]
      if let context = packages?.first?["presentedOfferingContext"] as? [String: Any] {
        options[PaywallProxy.PaywallOptionsKeys.presentedOfferingContext] =
          context.filter { !($0.value is NSNull) }
      }
    }
    let logic =
      args.flag("hasPurchaseLogic") == true
      ? HybridPurchaseLogicBridge(
        onPerformPurchase: { [weak self] in self?.emit("onPerformPurchaseRequest", $0) },
        onPerformRestore: { [weak self] in self?.emit("onPerformRestoreRequest", $0) })
      : nil
    let done: (String) -> Void = { reply.ok(["result": $0]) }
    onMain(reply) {
      if ifNeeded {
        self.paywalls.presentPaywallIfNeeded(
          options: options, purchaseLogicBridge: logic, paywallResultHandler: done)
      } else {
        self.paywalls.presentPaywall(
          options: options, purchaseLogicBridge: logic, paywallResultHandler: done)
        self.emit("paywallDisplayed")
      }
    }
  }

  private func checkpoint(_ args: Args, _ reply: Reply) throws {
    try needResources(["RevenueCat_RevenueCatUI", "RevenueCat_RevenueCat"])
    let identifier = try args.need("identifier")
    let callId = try args.need("callId")
    let ask = { (event: String, key: String) -> (String, [String: Any]) -> Void in
      return { [weak self] requestId, value in
        self?.emit(event, ["callId": callId, "requestId": requestId, key: value])
      }
    }
    Task { @MainActor in
      CheckpointProxy.present(
        identifier: identifier, callId: callId,
        customVariables: args.object("customVariables"),
        presentationMode: args.text("presentationMode"),
        onPassed: { [weak self] in
          self?.emit("checkpointPassed", ["callId": callId, "result": $0])
        },
        onError: { code, message in reply.fail(code, message) },
        onPaywallPresentationRequested: args.flag("useCustomPresenter") == true
          ? ask("checkpointPaywallPresentation", "params") : nil,
        onErrorDialogRequested: args.flag("hasErrorDialogFactory") == true
          ? ask("checkpointErrorDialogRequested", "error") : nil)
      // `present` starts in a main-actor task of its own and reports a failure
      // to start from there. This one runs after it.
      Task { @MainActor in reply.ok() }
    }
  }

  /// 0 is success, 1 the user cancelled, 2 an error.
  private func refund(_ reply: Reply) -> (ErrorContainer?) -> Void {
    return { error in
      let status = error == nil ? 0 : error?.info["userCancelled"] != nil ? 1 : 2
      reply.ok(["refundRequestStatus": status])
    }
  }
}

extension Screens: PaywallViewControllerDelegateWrapper {
  func paywallViewController(
    _ controller: PaywallViewController, didStartPurchaseWith packageDictionary: [String: Any]
  ) {
    emit("onPurchaseStarted", ["packageBeingPurchased": packageDictionary])
  }

  func paywallViewController(
    _ controller: PaywallViewController,
    didFinishPurchasingWith customerInfoDictionary: [String: Any],
    transaction transactionDictionary: [String: Any]
  ) {
    emit(
      "onPurchaseCompleted",
      ["customerInfo": customerInfoDictionary, "storeTransaction": transactionDictionary])
  }

  func paywallViewController(
    _ controller: PaywallViewController, didFailPurchasingWith errorDictionary: [String: Any]
  ) {
    emit("onPurchaseError", ["error": errorDictionary])
  }

  func paywallViewControllerDidCancelPurchase(_ controller: PaywallViewController) {
    emit("onPurchaseCancelled")
  }

  func paywallViewControllerDidStartRestore(_ controller: PaywallViewController) {
    emit("onRestoreStarted")
  }

  func paywallViewController(
    _ controller: PaywallViewController,
    didFinishRestoringWith customerInfoDictionary: [String: Any]
  ) {
    emit("onRestoreCompleted", ["customerInfo": customerInfoDictionary])
  }

  func paywallViewController(
    _ controller: PaywallViewController, didFailRestoringWith errorDictionary: [String: Any]
  ) {
    emit("onRestoreError", ["error": errorDictionary])
  }

  func paywallViewControllerDidOpenWebCheckout(_ controller: PaywallViewController) {
    emit("onWebCheckoutOpened")
  }

  func paywallViewController(_ controller: PaywallViewController, didOpenURL url: String) {
    emit("onUrlOpened", ["url": url])
  }

  func paywallViewController(
    _ controller: PaywallViewController, didTrackInteraction eventDictionary: [String: Any]
  ) {
    emit("onInteraction", eventDictionary)
  }

  func paywallViewController(
    _ controller: PaywallViewController, didTrackFlowEvent eventDictionary: [String: Any]
  ) {
    emit("onFlowEvent", eventDictionary)
  }

  func paywallViewControllerWasDismissed(_ controller: PaywallViewController) {
    emit("paywallDismissed")
  }

  func paywallViewController(
    _ controller: PaywallViewController, didInitiatePurchaseWith packageDictionary: [String: Any],
    requestId: String
  ) {
    emit(
      "onPurchaseInitiated",
      ["packageBeingPurchased": packageDictionary, "requestId": requestId])
  }
}

extension Screens: CustomerCenterViewControllerDelegateWrapper {
  func customerCenterViewControllerDidStartRestore(_ controller: CustomerCenterUIViewController) {
    emit("customerCenterRestoreStarted")
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController,
    didFinishRestoringWith customerInfoDictionary: [String: Any]
  ) {
    emit("customerCenterRestoreCompleted", ["customerInfo": customerInfoDictionary])
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController,
    didFailRestoringWith errorDictionary: [String: Any]
  ) {
    emit("customerCenterRestoreFailed", ["error": errorDictionary])
  }

  func customerCenterViewControllerDidShowManageSubscriptions(
    _ controller: CustomerCenterUIViewController
  ) {
    emit("customerCenterShowingManageSubscriptions")
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController,
    didStartRefundRequestForProductWithID productID: String
  ) {
    emit("customerCenterRefundRequestStarted", ["productIdentifier": productID])
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController,
    didCompleteRefundRequestForProductWithID productId: String, withStatus status: String
  ) {
    emit(
      "customerCenterRefundRequestCompleted",
      ["productIdentifier": productId, "refundRequestStatus": status])
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController,
    didCompleteFeedbackSurveyWithOptionID optionID: String
  ) {
    emit("customerCenterFeedbackSurveyCompleted", ["feedbackSurveyOptionId": optionID])
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController,
    didSelectCustomerCenterManagementOption optionID: String, withURL url: String?
  ) {
    emit(
      "customerCenterManagementOptionSelected",
      ["option": optionID, "url": url ?? NSNull()])
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController, didSelectCustomAction actionID: String,
    withPurchaseIdentifier purchaseIdentifier: String?
  ) {
    emit(
      "customerCenterCustomActionSelected",
      ["actionId": actionID, "purchaseIdentifier": purchaseIdentifier ?? NSNull()])
  }

  func customerCenterViewController(
    _ controller: CustomerCenterUIViewController, didSucceedWithPromotionalOffer offerId: String,
    customerInfoDictionary: [String: Any], transactionDictionary: [String: Any]
  ) {
    emit(
      "customerCenterPromotionalOfferSucceeded",
      [
        "offerId": offerId, "customerInfo": customerInfoDictionary,
        "transaction": transactionDictionary,
      ])
  }
}
