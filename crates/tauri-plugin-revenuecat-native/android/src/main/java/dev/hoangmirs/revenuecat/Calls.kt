@file:OptIn(InternalRevenueCatAPI::class, ExperimentalPreviewRevenueCatPurchasesAPI::class)

package dev.hoangmirs.revenuecat

import android.app.Activity
import com.revenuecat.purchases.DangerousSettings
import com.revenuecat.purchases.ExperimentalPreviewRevenueCatPurchasesAPI
import com.revenuecat.purchases.InternalRevenueCatAPI
import com.revenuecat.purchases.Purchases
import com.revenuecat.purchases.Store
import com.revenuecat.purchases.common.PlatformInfo
import com.revenuecat.purchases.hybridcommon.ErrorContainer
import com.revenuecat.purchases.hybridcommon.OnNullableResult
import com.revenuecat.purchases.hybridcommon.OnResult
import com.revenuecat.purchases.hybridcommon.OnResultAny
import com.revenuecat.purchases.hybridcommon.OnResultList
import com.revenuecat.purchases.hybridcommon.mappers.mapAsync
import com.revenuecat.purchases.interfaces.UpdatedCustomerInfoListener
import com.revenuecat.purchases.models.InAppMessageType
import com.revenuecat.purchases.hybridcommon.canMakePayments as sdkCanMakePayments
import com.revenuecat.purchases.hybridcommon.checkTrialOrIntroductoryPriceEligibility as sdkEligibility
import com.revenuecat.purchases.hybridcommon.collectDeviceIdentifiers as sdkCollectDeviceIdentifiers
import com.revenuecat.purchases.hybridcommon.configure as sdkConfigure
import com.revenuecat.purchases.hybridcommon.generateRewardVerificationToken as sdkRewardToken
import com.revenuecat.purchases.hybridcommon.getAdRewards as sdkGetAdRewards
import com.revenuecat.purchases.hybridcommon.getAppUserID as sdkGetAppUserID
import com.revenuecat.purchases.hybridcommon.getAttributesForCurrentUser as sdkGetAttributes
import com.revenuecat.purchases.hybridcommon.getCachedVirtualCurrencies as sdkCachedVirtualCurrencies
import com.revenuecat.purchases.hybridcommon.getCurrentAccessToken as sdkGetCurrentAccessToken
import com.revenuecat.purchases.hybridcommon.getCurrentOfferingForPlacement as sdkOfferingForPlacement
import com.revenuecat.purchases.hybridcommon.getCustomerInfo as sdkGetCustomerInfo
import com.revenuecat.purchases.hybridcommon.getOfferings as sdkGetOfferings
import com.revenuecat.purchases.hybridcommon.getProductInfo as sdkGetProductInfo
import com.revenuecat.purchases.hybridcommon.getStorefront as sdkGetStorefront
import com.revenuecat.purchases.hybridcommon.getVirtualCurrencies as sdkGetVirtualCurrencies
import com.revenuecat.purchases.hybridcommon.invalidateCustomerInfoCache as sdkInvalidateCustomerInfo
import com.revenuecat.purchases.hybridcommon.invalidateVirtualCurrenciesCache as sdkInvalidateCurrencies
import com.revenuecat.purchases.hybridcommon.isAdTrackingEnabled as sdkAdTrackingEnabled
import com.revenuecat.purchases.hybridcommon.isAnonymous as sdkIsAnonymous
import com.revenuecat.purchases.hybridcommon.isWebPurchaseRedemptionURL as sdkIsRedemptionURL
import com.revenuecat.purchases.hybridcommon.logIn as sdkLogIn
import com.revenuecat.purchases.hybridcommon.logInWithIdentity as sdkLogInWithIdentity
import com.revenuecat.purchases.hybridcommon.logOut as sdkLogOut
import com.revenuecat.purchases.hybridcommon.overridePreferredLocale as sdkOverridePreferredLocale
import com.revenuecat.purchases.hybridcommon.pollRewardVerification as sdkPollRewardVerification
import com.revenuecat.purchases.hybridcommon.purchasePackage as sdkPurchasePackage
import com.revenuecat.purchases.hybridcommon.purchaseProduct as sdkPurchaseProduct
import com.revenuecat.purchases.hybridcommon.purchaseSubscriptionOption as sdkPurchaseSubscriptionOption
import com.revenuecat.purchases.hybridcommon.redeemWebPurchase as sdkRedeemWebPurchase
import com.revenuecat.purchases.hybridcommon.removeAuthenticationListener as sdkRemoveAuthenticationListener
import com.revenuecat.purchases.hybridcommon.restorePurchases as sdkRestorePurchases
import com.revenuecat.purchases.hybridcommon.setAd as sdkSetAd
import com.revenuecat.purchases.hybridcommon.setAdGroup as sdkSetAdGroup
import com.revenuecat.purchases.hybridcommon.setAdjustID as sdkSetAdjustID
import com.revenuecat.purchases.hybridcommon.setAirbridgeDeviceID as sdkSetAirbridgeDeviceID
import com.revenuecat.purchases.hybridcommon.setAirshipChannelID as sdkSetAirshipChannelID
import com.revenuecat.purchases.hybridcommon.setAppsFlyerConversionData as sdkSetAppsFlyerConversionData
import com.revenuecat.purchases.hybridcommon.setAppsflyerID as sdkSetAppsflyerID
import com.revenuecat.purchases.hybridcommon.setAppstackAttributionParams as sdkSetAppstackParams
import com.revenuecat.purchases.hybridcommon.setAttributes as sdkSetAttributes
import com.revenuecat.purchases.hybridcommon.setAuthenticationListener as sdkSetAuthenticationListener
import com.revenuecat.purchases.hybridcommon.setCampaign as sdkSetCampaign
import com.revenuecat.purchases.hybridcommon.setCleverTapID as sdkSetCleverTapID
import com.revenuecat.purchases.hybridcommon.setCreative as sdkSetCreative
import com.revenuecat.purchases.hybridcommon.setDisplayName as sdkSetDisplayName
import com.revenuecat.purchases.hybridcommon.setEmail as sdkSetEmail
import com.revenuecat.purchases.hybridcommon.setFBAnonymousID as sdkSetFBAnonymousID
import com.revenuecat.purchases.hybridcommon.setFirebaseAppInstanceID as sdkSetFirebaseAppInstanceID
import com.revenuecat.purchases.hybridcommon.setKeyword as sdkSetKeyword
import com.revenuecat.purchases.hybridcommon.setKochavaDeviceID as sdkSetKochavaDeviceID
import com.revenuecat.purchases.hybridcommon.setLogHandler as sdkSetLogHandler
import com.revenuecat.purchases.hybridcommon.setLogLevel as sdkSetLogLevel
import com.revenuecat.purchases.hybridcommon.setMediaSource as sdkSetMediaSource
import com.revenuecat.purchases.hybridcommon.setMixpanelDistinctID as sdkSetMixpanelDistinctID
import com.revenuecat.purchases.hybridcommon.setMparticleID as sdkSetMparticleID
import com.revenuecat.purchases.hybridcommon.setOnesignalID as sdkSetOnesignalID
import com.revenuecat.purchases.hybridcommon.setOnesignalUserID as sdkSetOnesignalUserID
import com.revenuecat.purchases.hybridcommon.setPhoneNumber as sdkSetPhoneNumber
import com.revenuecat.purchases.hybridcommon.setPostHogUserID as sdkSetPostHogUserID
import com.revenuecat.purchases.hybridcommon.setProxyURLString as sdkSetProxyURL
import com.revenuecat.purchases.hybridcommon.setPushToken as sdkSetPushToken
import com.revenuecat.purchases.hybridcommon.setSingularDeviceID as sdkSetSingularDeviceID
import com.revenuecat.purchases.hybridcommon.setTenjinAnalyticsInstallationID as sdkSetTenjinID
import com.revenuecat.purchases.hybridcommon.showInAppMessagesIfNeeded as sdkShowInAppMessages
import com.revenuecat.purchases.hybridcommon.spendVirtualCurrencies as sdkSpendVirtualCurrencies
import com.revenuecat.purchases.hybridcommon.syncAttributesAndOfferingsIfNeeded as sdkSyncOfferings
import com.revenuecat.purchases.hybridcommon.syncPurchases as sdkSyncPurchases
import com.revenuecat.purchases.hybridcommon.trackAdDisplayed as sdkTrackAdDisplayed
import com.revenuecat.purchases.hybridcommon.trackAdFailedToLoad as sdkTrackAdFailedToLoad
import com.revenuecat.purchases.hybridcommon.trackAdLoaded as sdkTrackAdLoaded
import com.revenuecat.purchases.hybridcommon.trackAdOpened as sdkTrackAdOpened
import com.revenuecat.purchases.hybridcommon.trackAdRevenue as sdkTrackAdRevenue
import com.revenuecat.purchases.hybridcommon.trackAdRewardEarnedUnverified as sdkTrackRewardEarned
import com.revenuecat.purchases.hybridcommon.trackCustomPaywallImpression as sdkTrackCustomPaywall
import com.revenuecat.purchases.hybridcommon.trackRewardedAdPromptAccepted as sdkTrackPromptAccepted
import com.revenuecat.purchases.hybridcommon.trackRewardedAdPromptShown as sdkTrackPromptShown

/** Every SDK call without a screen of its own. `Screens.kt` holds the rest. */
internal class Calls(
  private val activity: Activity,
  private val emit: (String, Map<String, Any?>) -> Unit,
  private val screens: Screens,
) {
  fun run(method: String, args: Args, reply: Reply) {
    if (method !in EARLY && !Purchases.isConfigured) {
      throw CallError("NOT_CONFIGURED", "Call configure before $method")
    }
    val attribute = ATTRIBUTES[method]
    val track = AD_EVENTS[method]
    when {
      attribute != null -> reply.after { attribute.set(args.text(attribute.key)) }
      track != null -> reply.after { track(args.dense) }
      else -> route(method, args, reply)
    }
  }

  private fun route(method: String, args: Args, reply: Reply) {
    when (method) {
      "configure" -> reply.after { configure(args) }
      "isConfigured" -> reply.ok(mapOf("isConfigured" to Purchases.isConfigured))
      "setLogLevel" -> reply.after { sdkSetLogLevel(args.need("level")) }
      "setLogHandler" -> reply.after { sdkSetLogHandler { emit("log", it) } }
      "setProxyURL" -> reply.after { sdkSetProxyURL(args.text("url")) }
      "canMakePayments" -> sdkCanMakePayments(
        activity,
        args.ints("features") ?: emptyList(),
        object : OnResultAny<Boolean> {
          override fun onReceived(result: Boolean) = reply.ok(mapOf("canMakePayments" to result))

          override fun onError(errorContainer: ErrorContainer?) = reply.fail(errorContainer)
        },
      )

      "getCustomerInfo" -> sdkGetCustomerInfo(answer(reply, "customerInfo"))
      "invalidateCustomerInfoCache" -> reply.after { sdkInvalidateCustomerInfo() }
      "getAppUserID" -> reply.ok(mapOf("appUserID" to sdkGetAppUserID()))
      "isAnonymous" -> reply.ok(mapOf("isAnonymous" to sdkIsAnonymous()))
      "logIn" -> sdkLogIn(args.need("appUserID"), answer(reply))
      "logOut" -> sdkLogOut(answer(reply, "customerInfo"))
      "logInWithIdentity" -> sdkLogInWithIdentity(args.dense, answer(reply, "customerInfo"))
      "getCurrentAccessToken" -> reply.ok(mapOf("accessToken" to sdkGetCurrentAccessToken()))
      "setAuthenticationListener" -> reply.after {
        sdkSetAuthenticationListener(
          onError = { emit("authenticationError", mapOf("error" to it.info)) },
          onAccessTokenUpdated = { emit("accessTokenUpdated", mapOf("accessToken" to it)) },
        )
      }
      "removeAuthenticationListener" -> reply.after { sdkRemoveAuthenticationListener() }

      "getOfferings" -> sdkGetOfferings(answer(reply))
      "getCurrentOfferingForPlacement" ->
        sdkOfferingForPlacement(args.need("placementIdentifier"), nullable(reply))
      "syncAttributesAndOfferingsIfNeeded" -> sdkSyncOfferings(answer(reply))
      "getProducts" -> sdkGetProductInfo(
        args.texts("productIdentifiers"),
        args.text("type") ?: "SUBSCRIPTION",
        object : OnResultList {
          override fun onReceived(map: List<Map<String, Any?>>) = reply.ok(mapOf("products" to map))

          override fun onError(errorContainer: ErrorContainer) = reply.fail(errorContainer)
        },
      )
      "getStorefront" -> sdkGetStorefront { storefront ->
        if (storefront != null) {
          reply.ok(storefront)
        } else {
          reply.fail("NO_STOREFRONT", "The store gives no storefront for this account")
        }
      }
      "checkTrialOrIntroductoryPriceEligibility" ->
        reply.ok(sdkEligibility(args.texts("productIdentifiers")))

      "purchasePackage" -> {
        val aPackage = args.child("aPackage")
        val change = Change(args)
        sdkPurchasePackage(
          activity,
          aPackage.need("identifier"),
          aPackage.child("presentedOfferingContext").all,
          change.oldProduct,
          null,
          args.flag("googleIsPersonalizedPrice"),
          answer(reply),
          storeReplacementModeString = change.mode,
        )
      }
      "purchaseStoreProduct" -> {
        val product = args.child("product")
        val change = Change(args)
        sdkPurchaseProduct(
          activity,
          product.need("identifier"),
          product.need("productCategory"),
          null,
          change.oldProduct,
          null,
          args.flag("googleIsPersonalizedPrice"),
          product.map("presentedOfferingContext"),
          answer(reply),
          storeReplacementModeString = change.mode,
        )
      }
      "purchaseSubscriptionOption" -> {
        val option = args.child("subscriptionOption")
        val change = Change(args)
        sdkPurchaseSubscriptionOption(
          activity,
          option.need("productId"),
          option.need("id"),
          change.oldProduct,
          null,
          args.flag("googleIsPersonalizedPrice"),
          option.map("presentedOfferingContext"),
          answer(reply),
          storeReplacementModeString = change.mode,
        )
      }
      "restorePurchases" -> sdkRestorePurchases(answer(reply, "customerInfo"))
      "syncPurchases" -> sdkSyncPurchases(answer(reply, "customerInfo"))
      "syncAmazonPurchase" -> reply.after {
        Purchases.sharedInstance.syncAmazonPurchase(
          args.need("productID"),
          args.need("receiptID"),
          args.need("amazonUserID"),
          args.text("isoCurrencyCode"),
          args.number("price")?.toDouble(),
          args.number("purchaseTime")?.toLong() ?: throw badArgs("purchaseTime must be a number"),
        )
      }
      "showInAppMessages" -> reply.after {
        val types = args.ints("messageTypes")?.mapNotNull { InAppMessageType.values().getOrNull(it) }
        sdkShowInAppMessages(activity, types)
      }

      "getVirtualCurrencies" -> sdkGetVirtualCurrencies(answer(reply, "virtualCurrencies"))
      "getCachedVirtualCurrencies" ->
        reply.ok(mapOf("cachedVirtualCurrencies" to sdkCachedVirtualCurrencies()))
      "invalidateVirtualCurrenciesCache" -> reply.after { sdkInvalidateCurrencies() }
      "spendVirtualCurrencies" -> sdkSpendVirtualCurrencies(
        args.child("amounts").all,
        args.text("reference"),
        answer(reply, "virtualCurrencies"),
      )

      "parseAsWebPurchaseRedemption" -> {
        val url = args.need("urlString")
        val found = if (sdkIsRedemptionURL(url)) mapOf("redemptionLink" to url) else null
        reply.ok(mapOf("webPurchaseRedemption" to found))
      }
      "redeemWebPurchase" -> sdkRedeemWebPurchase(
        args.child("webPurchaseRedemption").need("redemptionLink"),
        answer(reply),
      )

      "setAttributes" -> reply.after {
        sdkSetAttributes(args.all.mapValues { (_, value) -> value?.toString() })
      }
      "getAttributes" -> reply.ok(mapOf("attributes" to sdkGetAttributes()))
      "setAppsFlyerConversionData" -> reply.after { sdkSetAppsFlyerConversionData(args.map("data")) }
      "setAppstackAttributionParams" -> sdkSetAppstackParams(args.child("data").dense, answer(reply))
      "collectDeviceIdentifiers" -> reply.after { sdkCollectDeviceIdentifiers() }

      "overridePreferredUILocale" -> reply.after { sdkOverridePreferredLocale(args.text("locale")) }
      "trackCustomPaywallImpression" -> reply.after { sdkTrackCustomPaywall(args.dense) }
      "setAdTrackingEnabled" -> reply.after {
        sdkAdTrackingEnabled = args.flag("enabled") ?: false
      }
      "isAdTrackingEnabled" -> reply.ok(mapOf("enabled" to sdkAdTrackingEnabled))
      "getAdRewards" -> sdkGetAdRewards(args.need("adUnitId"), nullable(reply))
      "generateRewardVerificationToken" -> reply.ok(sdkRewardToken(args.need("impressionId")))
      "pollRewardVerification" -> sdkPollRewardVerification(
        args.need("clientTransactionId"),
        answer(reply),
        args.map("trackingMetadata"),
      )

      in APPLE_ONLY -> throw unsupported("$method needs the App Store")
      else -> screens.run(method, args, reply)
    }
  }

  private fun configure(args: Args) {
    val dangerous = DangerousSettings()
    if (args.map("dangerousSettings")?.get("forceAllowTestStoreInReleaseBuilds") == true) {
      dangerous.forceAllowTestStoreInReleaseBuilds()
    }
    sdkConfigure(
      activity.applicationContext,
      args.need("apiKey"),
      args.text("appUserID"),
      args.text("purchasesAreCompletedBy")
        ?: args.map("purchasesAreCompletedBy")?.get("type") as? String,
      PlatformInfo("tauri", args.need("pluginVersion")),
      if (args.flag("useAmazon") == true) Store.AMAZON else Store.PLAY_STORE,
      dangerousSettings = dangerous,
      shouldShowInAppMessagesAutomatically = args.flag("shouldShowInAppMessagesAutomatically"),
      verificationMode = args.text("entitlementVerificationMode"),
      pendingTransactionsForPrepaidPlansEnabled =
        args.flag("pendingTransactionsForPrepaidPlansEnabled"),
      diagnosticsEnabled = args.flag("diagnosticsEnabled"),
      automaticDeviceIdentifierCollectionEnabled =
        args.flag("automaticDeviceIdentifierCollectionEnabled"),
      preferredLocale = args.text("preferredUILocaleOverride"),
      iamEnabled = args.flag("iamEnabled"),
      deviceIdentifierCollectionMode = args.text("deviceIdentifierCollectionMode"),
      adTrackingEnabled = args.flag("adTrackingEnabled"),
    )
    Purchases.sharedInstance.updatedCustomerInfoListener = UpdatedCustomerInfoListener { info ->
      info.mapAsync { emit("customerInfoUpdated", mapOf("customerInfo" to it)) }
    }
  }

  /** The subscription this purchase replaces, and how. */
  private class Change(args: Args) {
    private val store = args.map("storeProductChangeInfo")
    private val google = args.map("googleProductChangeInfo")

    val oldProduct = (store ?: google)?.get("oldProductIdentifier") as? String
    val mode = if (store != null) {
      store["replacementMode"] as? String
    } else {
      // Google's own numbers for its replacement modes.
      when ((google?.get("prorationMode") as? Number)?.toInt()) {
        1 -> "WITH_TIME_PRORATION"
        2 -> "CHARGE_PRORATED_PRICE"
        3 -> "WITHOUT_PRORATION"
        5 -> "CHARGE_FULL_PRICE"
        6 -> "DEFERRED"
        else -> null
      }
    }
  }

  private class Attribute(val key: String, val set: (String?) -> Unit)

  private companion object {
    /** These work before `configure`. */
    val EARLY = setOf(
      "configure", "isConfigured", "canMakePayments", "parseAsWebPurchaseRedemption", "setLogHandler",
      "setLogLevel", "setProxyURL",
    )

    val APPLE_ONLY = setOf(
      "beginRefundRequestForActiveEntitlement", "beginRefundRequestForEntitlement",
      "beginRefundRequestForProduct", "enableAdServicesAttributionTokenCollection",
      "getEligibleWinBackOffersForPackage", "getEligibleWinBackOffersForProduct",
      "getPromotionalOffer", "presentCodeRedemptionSheet", "purchaseDiscountedPackage",
      "purchaseDiscountedProduct", "purchasePackageWithWinBackOffer",
      "purchaseProductWithWinBackOffer", "recordPurchase", "setSimulatesAskToBuyInSandbox",
      "startPromotedPurchase",
    )

    /** Each one sets a customer attribute from the argument of the same name. */
    val ATTRIBUTES = mapOf(
      "setEmail" to Attribute("email") { sdkSetEmail(it) },
      "setPhoneNumber" to Attribute("phoneNumber") { sdkSetPhoneNumber(it) },
      "setDisplayName" to Attribute("displayName") { sdkSetDisplayName(it) },
      "setPushToken" to Attribute("pushToken") { sdkSetPushToken(it) },
      "setAdjustID" to Attribute("adjustID") { sdkSetAdjustID(it) },
      "setAirbridgeDeviceID" to Attribute("airbridgeDeviceID") { sdkSetAirbridgeDeviceID(it) },
      "setAirshipChannelID" to Attribute("airshipChannelID") { sdkSetAirshipChannelID(it) },
      "setAppsflyerID" to Attribute("appsflyerID") { sdkSetAppsflyerID(it) },
      "setCleverTapID" to Attribute("cleverTapID") { sdkSetCleverTapID(it) },
      "setFBAnonymousID" to Attribute("fbAnonymousID") { sdkSetFBAnonymousID(it) },
      "setFirebaseAppInstanceID" to
        Attribute("firebaseAppInstanceID") { sdkSetFirebaseAppInstanceID(it) },
      "setKochavaDeviceID" to Attribute("kochavaDeviceID") { sdkSetKochavaDeviceID(it) },
      "setMixpanelDistinctID" to Attribute("mixpanelDistinctID") { sdkSetMixpanelDistinctID(it) },
      "setMparticleID" to Attribute("mparticleID") { sdkSetMparticleID(it) },
      "setOnesignalID" to Attribute("onesignalID") { sdkSetOnesignalID(it) },
      "setOnesignalUserID" to Attribute("onesignalUserID") { sdkSetOnesignalUserID(it) },
      "setPostHogUserID" to Attribute("postHogUserID") { sdkSetPostHogUserID(it) },
      "setSingularDeviceID" to Attribute("singularDeviceID") { sdkSetSingularDeviceID(it) },
      "setTenjinAnalyticsInstallationID" to
        Attribute("tenjinAnalyticsInstallationID") { sdkSetTenjinID(it) },
      "setMediaSource" to Attribute("mediaSource") { sdkSetMediaSource(it) },
      "setCampaign" to Attribute("campaign") { sdkSetCampaign(it) },
      "setAdGroup" to Attribute("adGroup") { sdkSetAdGroup(it) },
      "setAd" to Attribute("ad") { sdkSetAd(it) },
      "setKeyword" to Attribute("keyword") { sdkSetKeyword(it) },
      "setCreative" to Attribute("creative") { sdkSetCreative(it) },
    )

    val AD_EVENTS = mapOf<String, (Map<String, Any?>) -> Unit>(
      "trackAdDisplayed" to { sdkTrackAdDisplayed(it) },
      "trackAdOpened" to { sdkTrackAdOpened(it) },
      "trackAdRevenue" to { sdkTrackAdRevenue(it) },
      "trackAdLoaded" to { sdkTrackAdLoaded(it) },
      "trackAdFailedToLoad" to { sdkTrackAdFailedToLoad(it) },
      "trackAdRewardEarnedUnverified" to { sdkTrackRewardEarned(it) },
      "trackRewardedAdPromptShown" to { sdkTrackPromptShown(it) },
      "trackRewardedAdPromptAccepted" to { sdkTrackPromptAccepted(it) },
    )

    /** The SDK's result as an answer, under [key] when there is one. */
    fun answer(reply: Reply, key: String? = null) = object : OnResult {
      override fun onReceived(map: Map<String, *>) =
        reply.ok(if (key == null) map else mapOf(key to map))

      override fun onError(errorContainer: ErrorContainer) = reply.fail(errorContainer)
    }

    fun nullable(reply: Reply) = object : OnNullableResult {
      override fun onReceived(map: Map<String, *>?) = reply.ok(map)

      override fun onError(errorContainer: ErrorContainer) = reply.fail(errorContainer)
    }
  }
}
