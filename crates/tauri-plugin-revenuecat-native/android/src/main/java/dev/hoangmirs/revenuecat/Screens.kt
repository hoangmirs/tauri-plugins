@file:OptIn(InternalRevenueCatAPI::class)

package dev.hoangmirs.revenuecat

import android.app.Activity
import android.content.Intent
import android.net.Uri
import androidx.fragment.app.FragmentActivity
import com.revenuecat.purchases.InternalRevenueCatAPI
import com.revenuecat.purchases.PresentedOfferingContext
import com.revenuecat.purchases.Purchases
import com.revenuecat.purchases.hybridcommon.ui.CheckpointListener
import com.revenuecat.purchases.hybridcommon.ui.CustomerCenterListenerWrapper
import com.revenuecat.purchases.hybridcommon.ui.HybridPurchaseLogicBridge
import com.revenuecat.purchases.hybridcommon.ui.PaywallListenerWrapper
import com.revenuecat.purchases.hybridcommon.ui.PaywallResultListener
import com.revenuecat.purchases.hybridcommon.ui.PaywallSource
import com.revenuecat.purchases.hybridcommon.ui.PresentPaywallOptions
import com.revenuecat.purchases.hybridcommon.ui.cancelErrorDialogs
import com.revenuecat.purchases.hybridcommon.ui.completePaywallPresentation
import com.revenuecat.purchases.hybridcommon.ui.detachCheckpoint
import com.revenuecat.purchases.hybridcommon.ui.presentCheckpoint
import com.revenuecat.purchases.hybridcommon.ui.presentPaywallFromFragment
import com.revenuecat.purchases.hybridcommon.ui.resolveErrorDialog
import com.revenuecat.purchases.ui.revenuecatui.customercenter.ShowCustomerCenter

/** RevenueCat's hosted screens, and the store's page for subscriptions. */
internal class Screens(
  private val activity: Activity,
  private val emit: (String, Map<String, Any?>) -> Unit,
  private val startCustomerCenter: (Intent) -> Unit,
) {
  private var paywallOpen = false

  /** The page's call that waits for the Customer Center to close. */
  private var customerCenter: Reply? = null

  fun run(method: String, args: Args, reply: Reply) {
    when (method) {
      "presentPaywall" -> presentPaywall(args, null, reply)
      "presentPaywallIfNeeded" ->
        presentPaywall(args, args.need("requiredEntitlementIdentifier"), reply)
      "presentCustomerCenter" -> onMain(reply) { presentCustomerCenter(reply) }
      "showManageSubscriptions" -> onMain(reply) {
        // Amazon and Google each have a page of their own, and the SDK knows
        // which one this customer bought from.
        Purchases.sharedInstance.getCustomerInfo(manageSubscriptions(reply))
      }
      "resumePurchaseInitiated" -> reply.after {
        PaywallListenerWrapper.resumePurchasePackageInitiated(
          args.need("requestId"),
          args.flag("shouldProceed") ?: true,
        )
      }
      "resumePurchaseLogicPurchase", "resumePurchaseLogicRestore" -> reply.after {
        HybridPurchaseLogicBridge.resolveResult(
          args.need("requestId"),
          args.need("result"),
          args.map("error")?.get("message") as? String,
        )
      }

      "checkpoint" -> checkpoint(args, reply)
      "completePaywallPresentation" -> {
        val id = args.need("requestId")
        onMain(reply) {
          completePaywallPresentation(id, args.text("result") ?: "NAVIGATED_BACK")
          reply.ok()
        }
      }
      "resolveErrorDialog" -> {
        val id = args.need("requestId")
        val outcome =
          mapOf("type" to (args.text("type") ?: "useDefault"), "dialog" to args.map("dialog"))
        onMain(reply) {
          resolveErrorDialog(id, outcome)
          reply.ok()
        }
      }
      "detachPaywallPresenter" -> {
        val id = args.need("callId")
        onMain(reply) {
          detachCheckpoint(id, args.text("activeRequestId"))
          reply.ok()
        }
      }
      "detachErrorDialogFactory" -> {
        val id = args.need("callId")
        onMain(reply) {
          cancelErrorDialogs(id)
          reply.ok()
        }
      }
      else -> throw CallError("UNKNOWN_METHOD", "No method $method")
    }
  }

  private fun onMain(reply: Reply, block: () -> Unit) {
    activity.runOnUiThread { reply.catching(block) }
  }

  private fun presentPaywall(args: Args, entitlement: String?, reply: Reply) {
    val host = activity as? FragmentActivity
      ?: throw CallError("NO_SCREEN", "A paywall needs a FragmentActivity")
    val options = PresentPaywallOptions(
      paywallResultListener = object : PaywallResultListener {
        override fun onPaywallResult(paywallResult: String) {
          paywallOpen = false
          reply.ok(mapOf("result" to paywallResult))
          if (paywallResult != "NOT_PRESENTED") emit("paywallDismissed", emptyMap())
        }
      },
      paywallSource = source(args.map("offering")),
      requiredEntitlementIdentifier = entitlement,
      shouldDisplayDismissButton = args.flag("displayCloseButton") ?: false,
      customVariables = args.map("customVariables"),
      paywallListener = PaywallEvents(emit),
      purchaseLogic = if (args.flag("hasPurchaseLogic") == true) {
        HybridPurchaseLogicBridge(
          onPerformPurchase = { emit("onPerformPurchaseRequest", it) },
          onPerformRestore = { emit("onPerformRestoreRequest", it) },
        )
      } else {
        null
      },
    )
    onMain(reply) {
      if (paywallOpen) throw CallError("ALREADY_OPEN", "A paywall is already open")
      paywallOpen = true
      try {
        presentPaywallFromFragment(host, options)
      } catch (e: IllegalStateException) {
        paywallOpen = false
        throw e
      }
      if (entitlement == null) emit("paywallDisplayed", emptyMap())
    }
  }

  private fun source(offering: Map<String, Any?>?): PaywallSource {
    val id = offering?.get("identifier") as? String ?: return PaywallSource.DefaultOffering
    val first = (offering["availablePackages"] as? List<*>)?.firstOrNull() as? Map<*, *>
    val context = first?.get("presentedOfferingContext") as? Map<*, *>
    val targeting = context?.get("targetingContext") as? Map<*, *>
    val revision = (targeting?.get("revision") as? Number)?.toInt()
    val rule = targeting?.get("ruleId") as? String
    return PaywallSource.OfferingIdentifierWithPresentedOfferingContext(
      offeringIdentifier = id,
      presentedOfferingContext = PresentedOfferingContext(
        offeringIdentifier = context?.get("offeringIdentifier") as? String ?: id,
        placementIdentifier = context?.get("placementIdentifier") as? String,
        targetingContext = if (revision != null && rule != null) {
          PresentedOfferingContext.TargetingContext(revision, rule)
        } else {
          null
        },
      ),
    )
  }

  private fun checkpoint(args: Args, reply: Reply) {
    val identifier = args.need("identifier")
    val callId = args.need("callId")
    onMain(reply) {
      presentCheckpoint(
        identifier = identifier,
        callId = callId,
        customVariables = args.map("customVariables"),
        presentationMode = args.text("presentationMode"),
        useCustomPaywallPresenter = args.flag("useCustomPresenter") ?: false,
        hasErrorDialogFactory = args.flag("hasErrorDialogFactory") ?: false,
        listener = object : CheckpointListener {
          override fun onCheckpointPassed(result: Map<String, Any?>) =
            emit("checkpointPassed", mapOf("callId" to callId, "result" to result))

          override fun onCheckpointError(code: String, message: String) = reply.fail(code, message)

          override fun onPaywallPresentationRequested(requestId: String, params: Map<String, Any?>) =
            emit(
              "checkpointPaywallPresentation",
              mapOf("callId" to callId, "requestId" to requestId, "params" to params),
            )

          override fun onErrorDialogRequested(requestId: String, error: Map<String, Any?>) =
            emit(
              "checkpointErrorDialogRequested",
              mapOf("callId" to callId, "requestId" to requestId, "error" to error),
            )
        },
      )
      // A failure to start arrives before this line, and the first answer counts.
      reply.ok()
    }
  }

  private fun presentCustomerCenter(reply: Reply) {
    if (customerCenter != null) {
      throw CallError("ALREADY_OPEN", "The Customer Center is already open")
    }
    Purchases.sharedInstance.customerCenterListener = CustomerCenterEvents(emit)
    startCustomerCenter(ShowCustomerCenter().createIntent(activity, Unit))
    customerCenter = reply
  }

  fun customerCenterClosed() {
    customerCenter?.ok()
    customerCenter = null
  }

  private fun manageSubscriptions(reply: Reply) =
    object : com.revenuecat.purchases.interfaces.ReceiveCustomerInfoCallback {
      override fun onReceived(customerInfo: com.revenuecat.purchases.CustomerInfo) =
        onMain(reply) {
          val page = customerInfo.managementURL
            ?: Uri.parse("https://play.google.com/store/account/subscriptions")
          activity.startActivity(Intent(Intent.ACTION_VIEW, page))
          reply.ok()
        }

      override fun onError(error: com.revenuecat.purchases.PurchasesError) =
        reply.fail(error.code.code.toString(), error.message)
    }
}

private class PaywallEvents(
  private val emit: (String, Map<String, Any?>) -> Unit,
) : PaywallListenerWrapper() {
  override fun onPurchaseStarted(rcPackage: Map<String, Any?>) =
    emit("onPurchaseStarted", mapOf("packageBeingPurchased" to rcPackage))

  override fun onPurchaseCompleted(
    customerInfo: Map<String, Any?>,
    storeTransaction: Map<String, Any?>,
  ) = emit(
    "onPurchaseCompleted",
    mapOf("customerInfo" to customerInfo, "storeTransaction" to storeTransaction),
  )

  override fun onPurchaseError(error: Map<String, Any?>) =
    emit("onPurchaseError", mapOf("error" to error))

  override fun onPurchaseCancelled() = emit("onPurchaseCancelled", emptyMap())

  override fun onRestoreStarted() = emit("onRestoreStarted", emptyMap())

  override fun onRestoreCompleted(customerInfo: Map<String, Any?>) =
    emit("onRestoreCompleted", mapOf("customerInfo" to customerInfo))

  override fun onRestoreError(error: Map<String, Any?>) =
    emit("onRestoreError", mapOf("error" to error))

  override fun onWebCheckoutOpened() = emit("onWebCheckoutOpened", emptyMap())

  override fun onUrlOpened(url: String) = emit("onUrlOpened", mapOf("url" to url))

  override fun onInteraction(event: Map<String, Any>) = emit("onInteraction", event)

  override fun onFlowEvent(event: Map<String, Any>) = emit("onFlowEvent", event)

  override fun onPurchasePackageInitiated(rcPackage: Map<String, Any?>, requestId: String) =
    emit(
      "onPurchaseInitiated",
      mapOf("packageBeingPurchased" to rcPackage, "requestId" to requestId),
    )
}

private class CustomerCenterEvents(
  private val emit: (String, Map<String, Any?>) -> Unit,
) : CustomerCenterListenerWrapper() {
  override fun onFeedbackSurveyCompletedWrapper(feedbackSurveyOptionId: String) = emit(
    "customerCenterFeedbackSurveyCompleted",
    mapOf("feedbackSurveyOptionId" to feedbackSurveyOptionId),
  )

  override fun onRestoreCompletedWrapper(customerInfo: Map<String, Any?>) =
    emit("customerCenterRestoreCompleted", mapOf("customerInfo" to customerInfo))

  override fun onRestoreFailedWrapper(error: Map<String, Any?>) =
    emit("customerCenterRestoreFailed", mapOf("error" to error))

  override fun onRestoreStartedWrapper() = emit("customerCenterRestoreStarted", emptyMap())

  override fun onShowingManageSubscriptionsWrapper() =
    emit("customerCenterShowingManageSubscriptions", emptyMap())

  override fun onManagementOptionSelectedWrapper(action: String, url: String?) =
    emit("customerCenterManagementOptionSelected", mapOf("option" to action, "url" to url))

  @Deprecated("onCustomActionSelectedWrapper reports the same tap.")
  override fun onManagementOptionSelectedWrapper(
    action: String,
    customAction: String?,
    purchaseIdentifier: String?,
  ) = Unit

  override fun onCustomActionSelectedWrapper(actionId: String, purchaseIdentifier: String?) = emit(
    "customerCenterCustomActionSelected",
    mapOf("actionId" to actionId, "purchaseIdentifier" to purchaseIdentifier),
  )

  override fun onPromotionalOfferSucceededWrapper(
    customerInfo: Map<String, Any?>,
    transaction: Map<String, Any?>,
    offerId: String,
  ) = emit(
    "customerCenterPromotionalOfferSucceeded",
    mapOf("offerId" to offerId, "customerInfo" to customerInfo, "transaction" to transaction),
  )
}
