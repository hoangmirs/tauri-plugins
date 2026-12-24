import type {
  AccessTokenUpdatedListener,
  AuthenticationErrorListener,
  BILLING_FEATURE,
  ConfiguredAdRewards,
  CustomerAttribute,
  CustomerInfo,
  CustomerInfoUpdateListener,
  GoogleProductChangeInfo,
  IdentityCredential,
  IN_APP_MESSAGE_TYPE,
  IntroEligibility,
  LOG_LEVEL,
  LogHandler,
  LogInResult,
  MakePurchaseResult,
  PRODUCT_CATEGORY,
  PurchasesConfiguration,
  PurchasesEntitlementInfo,
  PurchasesOffering,
  PurchasesOfferings,
  PurchasesPackage,
  PurchasesPromotionalOffer,
  PurchasesStoreProduct,
  PurchasesStoreProductDiscount,
  PurchasesStoreTransaction,
  PurchasesVirtualCurrencies,
  PurchasesWinBackOffer,
  REFUND_REQUEST_STATUS,
  StoreProductChangeInfo,
  Storefront,
  SubscriptionOption,
  WebPurchaseRedemption,
  WebPurchaseRedemptionResult,
} from "@revenuecat/purchases-typescript-internal";
import { call, listen, listenAll, toPurchasesError } from "./bridge.ts";
import type { Unlisten } from "./bridge.ts";

/** How an Android purchase replaces a subscription the customer has. */
export interface ReplacementOptions {
  storeProductChangeInfo?: StoreProductChangeInfo | null;
  googleProductChangeInfo?: GoogleProductChangeInfo | null;
  googleIsPersonalizedPrice?: boolean | null;
}

export interface PurchasePackageOptions extends ReplacementOptions {
  aPackage: PurchasesPackage;
  /** Web only: the email for the receipt. The checkout asks for it otherwise. */
  customerEmail?: string;
  /** Web only: the checkout's language, such as `"vi"`. */
  selectedLocale?: string;
}

export interface SyncAmazonPurchaseOptions {
  productID: string;
  receiptID: string;
  amazonUserID: string;
  isoCurrencyCode?: string | null;
  price?: number | null;
  /** Milliseconds since 1970. */
  purchaseTime: number;
}

/** What an ad event says of its ad. */
export interface AdEvent {
  networkName?: string | null;
  /** `"AdMob"`, `"AppLovin"` or another mediator's name. */
  mediatorName: string;
  /** Such as `"banner"`, `"interstitial"`, `"rewarded"` or `"app_open"`. */
  adFormat: string;
  placement?: string | null;
  adUnitId: string;
  impressionId: string;
}

export interface AdRevenueEvent extends AdEvent {
  /** Millionths of one unit of `currency`. */
  revenueMicros: number;
  /** ISO 4217. */
  currency: string;
  precision: "exact" | "publisher_defined" | "estimated" | "unknown";
}

export interface AdFailedToLoadEvent
  extends Omit<AdEvent, "networkName" | "impressionId"> {
  mediatorErrorCode?: number | null;
}

export type RewardedAdPrompt = Pick<AdEvent, "mediatorName" | "adUnitId" | "placement">;

export interface PromotedPurchase {
  productIdentifier: string;
  /** Opens the purchase sheet. Call it when the app is ready, or never. */
  purchase: () => Promise<MakePurchaseResult>;
}

type Discounted = { discount: PurchasesPromotionalOffer };
type WinBack = { winBackOffer: PurchasesWinBackOffer };
type Refund = { refundRequestStatus: REFUND_REQUEST_STATUS };

/**
 * RevenueCat's SDK. Names, arguments and results are the same as in its
 * Capacitor SDK, so its documentation applies.
 *
 * Each method rejects with a `PurchasesError`. A method the platform does not
 * have rejects with the code `UNSUPPORTED_PLATFORM`.
 */
export const Purchases = {
  // Start

  /** Starts the SDK. Call it once, at launch, before the rest. */
  configure: (configuration: PurchasesConfiguration) => call("configure", configuration),
  isConfigured: () => call<{ isConfigured: boolean }>("isConfigured"),
  setLogLevel: (options: { level: LOG_LEVEL }) => call("setLogLevel", options),
  /** Sends the SDK's log to `handler`, in place of the console. */
  async setLogHandler(handler: LogHandler): Promise<Unlisten> {
    const stop = await listen<{ logLevel: LOG_LEVEL; message: string }>("log", (line) =>
      handler(line.logLevel, line.message),
    );
    await call("setLogHandler");
    return stop;
  },
  /** Call it before `configure`. */
  setProxyURL: (options: { url: string | null }) => call("setProxyURL", options),
  /** `features` are Google Play's own. Other stores ignore them. */
  canMakePayments: (options: { features?: BILLING_FEATURE[] } = {}) =>
    call<{ canMakePayments: boolean }>("canMakePayments", options),
  /** iOS and macOS sandbox only. */
  setSimulatesAskToBuyInSandbox: (options: { simulatesAskToBuyInSandbox: boolean }) =>
    call("setSimulatesAskToBuyInSandbox", options),

  // Customer

  getCustomerInfo: () => call<{ customerInfo: CustomerInfo }>("getCustomerInfo"),
  invalidateCustomerInfoCache: () => call("invalidateCustomerInfoCache"),
  /**
   * Hears each change of the customer's entitlements. It hears the last known
   * customer at once when there is one. Await the result to stop.
   */
  addCustomerInfoUpdateListener: (listener: CustomerInfoUpdateListener): Promise<Unlisten> =>
    listen<{ customerInfo: CustomerInfo }>("customerInfoUpdated", (data) =>
      listener(data.customerInfo),
    ),
  getAppUserID: () => call<{ appUserID: string }>("getAppUserID"),
  isAnonymous: () => call<{ isAnonymous: boolean }>("isAnonymous"),
  logIn: (options: { appUserID: string }) => call<LogInResult>("logIn", options),
  logOut: () => call<{ customerInfo: CustomerInfo }>("logOut"),

  // Sign-in through a provider's token. RevenueCat calls this experimental.

  logInWithIdentity: (identity: IdentityCredential) =>
    call<{ customerInfo: CustomerInfo }>("logInWithIdentity", identity),
  getCurrentAccessToken: () => call<{ accessToken: string | null }>("getCurrentAccessToken"),
  async addAuthenticationListener(listener: {
    onError?: AuthenticationErrorListener;
    onAccessTokenUpdated?: AccessTokenUpdatedListener;
  }): Promise<Unlisten> {
    const { onError, onAccessTokenUpdated } = listener;
    const stop = await listenAll({
      authenticationError:
        onError && ((data: { error: unknown }) => onError(toPurchasesError(data.error))),
      accessTokenUpdated:
        onAccessTokenUpdated &&
        ((data: { accessToken: string | null }) => onAccessTokenUpdated(data.accessToken)),
    });
    await call("setAuthenticationListener");
    return stop;
  },

  // Products

  getOfferings: () => call<PurchasesOfferings>("getOfferings"),
  getCurrentOfferingForPlacement: (options: { placementIdentifier: string }) =>
    call<PurchasesOffering | null>("getCurrentOfferingForPlacement", options),
  syncAttributesAndOfferingsIfNeeded: () =>
    call<PurchasesOfferings>("syncAttributesAndOfferingsIfNeeded"),
  /** `type` is for Google Play, and is `SUBSCRIPTION` when absent. */
  getProducts: (options: { productIdentifiers: string[]; type?: PRODUCT_CATEGORY }) =>
    call<{ products: PurchasesStoreProduct[] }>("getProducts", options),
  getStorefront: () => call<Storefront>("getStorefront"),
  /** Android always answers "unknown". */
  checkTrialOrIntroductoryPriceEligibility: (options: { productIdentifiers: string[] }) =>
    call<Record<string, IntroEligibility>>("checkTrialOrIntroductoryPriceEligibility", options),

  // Purchases

  purchasePackage: (options: PurchasePackageOptions) =>
    call<MakePurchaseResult>("purchasePackage", options),
  purchaseStoreProduct: (options: ReplacementOptions & { product: PurchasesStoreProduct }) =>
    call<MakePurchaseResult>("purchaseStoreProduct", options),
  /** Google Play only. */
  purchaseSubscriptionOption: (
    options: ReplacementOptions & { subscriptionOption: SubscriptionOption },
  ) => call<MakePurchaseResult>("purchaseSubscriptionOption", options),
  /** Call it only from a button: the App Store can ask for a password. */
  restorePurchases: () => call<{ customerInfo: CustomerInfo }>("restorePurchases"),
  syncPurchases: () => call<{ customerInfo: CustomerInfo }>("syncPurchases"),
  /** For an app that completes its own purchases. iOS and macOS only. */
  recordPurchase: (options: { productID: string }) =>
    call<{ transaction: PurchasesStoreTransaction }>("recordPurchase", options),
  /** For an app that completes its own purchases. Amazon only. */
  syncAmazonPurchase: (options: SyncAmazonPurchaseOptions) => call("syncAmazonPurchase", options),

  // App Store offers: iOS and macOS only

  getPromotionalOffer: (options: {
    product: PurchasesStoreProduct;
    discount: PurchasesStoreProductDiscount;
  }) => call<PurchasesPromotionalOffer>("getPromotionalOffer", options),
  purchaseDiscountedPackage: (options: Discounted & { aPackage: PurchasesPackage }) =>
    call<MakePurchaseResult>("purchaseDiscountedPackage", options),
  purchaseDiscountedProduct: (options: Discounted & { product: PurchasesStoreProduct }) =>
    call<MakePurchaseResult>("purchaseDiscountedProduct", options),
  /** Win-back offers need iOS 18 or macOS 15. */
  getEligibleWinBackOffersForProduct: (options: { product: PurchasesStoreProduct }) =>
    call<{ eligibleWinBackOffers: PurchasesWinBackOffer[] }>(
      "getEligibleWinBackOffersForProduct",
      options,
    ),
  getEligibleWinBackOffersForPackage: (options: { aPackage: PurchasesPackage }) =>
    call<{ eligibleWinBackOffers: PurchasesWinBackOffer[] }>(
      "getEligibleWinBackOffersForPackage",
      options,
    ),
  purchaseProductWithWinBackOffer: (options: WinBack & { product: PurchasesStoreProduct }) =>
    call<MakePurchaseResult>("purchaseProductWithWinBackOffer", options),
  purchasePackageWithWinBackOffer: (options: WinBack & { aPackage: PurchasesPackage }) =>
    call<MakePurchaseResult>("purchasePackageWithWinBackOffer", options),
  /** Hears a tap on a product the App Store promotes. */
  addPromotedPurchaseListener: (listener: (promoted: PromotedPurchase) => void) =>
    listen<{ callId: string; productIdentifier: string }>("promotedProductReady", (data) =>
      listener({
        productIdentifier: data.productIdentifier,
        purchase: () => call<MakePurchaseResult>("startPromotedPurchase", { callId: data.callId }),
      }),
    ),

  // The store's own screens

  /** iOS, Android and macOS. */
  showManageSubscriptions: () => call("showManageSubscriptions"),
  /** iOS only. */
  presentCodeRedemptionSheet: () => call("presentCodeRedemptionSheet"),
  /** iOS 16 and Android: a billing problem, a price change and the like. */
  showInAppMessages: (options: { messageTypes?: IN_APP_MESSAGE_TYPE[] } = {}) =>
    call("showInAppMessages", options),
  /** The three refund requests are iOS only. */
  beginRefundRequestForActiveEntitlement: () =>
    call<Refund>("beginRefundRequestForActiveEntitlement"),
  beginRefundRequestForEntitlement: (options: { entitlementInfo: PurchasesEntitlementInfo }) =>
    call<Refund>("beginRefundRequestForEntitlement", options),
  beginRefundRequestForProduct: (options: { storeProduct: PurchasesStoreProduct }) =>
    call<Refund>("beginRefundRequestForProduct", options),

  // Virtual currencies

  getVirtualCurrencies: () =>
    call<{ virtualCurrencies: PurchasesVirtualCurrencies }>("getVirtualCurrencies"),
  getCachedVirtualCurrencies: () =>
    call<{ cachedVirtualCurrencies: PurchasesVirtualCurrencies | null }>(
      "getCachedVirtualCurrencies",
    ),
  invalidateVirtualCurrenciesCache: () => call("invalidateVirtualCurrenciesCache"),
  /** `amounts` holds whole numbers by currency code. */
  spendVirtualCurrencies: (options: { amounts: Record<string, number>; reference?: string }) =>
    call<{ virtualCurrencies: PurchasesVirtualCurrencies }>("spendVirtualCurrencies", options),

  // A purchase made on the web, opened in the app through its link

  parseAsWebPurchaseRedemption: (options: { urlString: string }) =>
    call<{ webPurchaseRedemption: WebPurchaseRedemption | null }>(
      "parseAsWebPurchaseRedemption",
      options,
    ),
  redeemWebPurchase: (options: { webPurchaseRedemption: WebPurchaseRedemption }) =>
    call<WebPurchaseRedemptionResult>("redeemWebPurchase", options),

  // Customer attributes. `null` deletes one.

  setAttributes: (attributes: Record<string, string | null>) => call("setAttributes", attributes),
  getAttributes: () => call<{ attributes: CustomerAttribute[] }>("getAttributes"),
  setEmail: (options: { email: string | null }) => call("setEmail", options),
  setPhoneNumber: (options: { phoneNumber: string | null }) => call("setPhoneNumber", options),
  setDisplayName: (options: { displayName: string | null }) => call("setDisplayName", options),
  setPushToken: (options: { pushToken: string | null }) => call("setPushToken", options),

  // Attribution

  collectDeviceIdentifiers: () => call("collectDeviceIdentifiers"),
  /** iOS and macOS only. */
  enableAdServicesAttributionTokenCollection: () =>
    call("enableAdServicesAttributionTokenCollection"),
  setAdjustID: (options: { adjustID: string | null }) => call("setAdjustID", options),
  setAirbridgeDeviceID: (options: { airbridgeDeviceID: string | null }) =>
    call("setAirbridgeDeviceID", options),
  setAirshipChannelID: (options: { airshipChannelID: string | null }) =>
    call("setAirshipChannelID", options),
  setAppsflyerID: (options: { appsflyerID: string | null }) => call("setAppsflyerID", options),
  setAppsFlyerConversionData: (options: { data: Record<string, unknown> | null }) =>
    call("setAppsFlyerConversionData", options),
  setAppstackAttributionParams: (options: { data: Record<string, unknown> }) =>
    call<PurchasesOfferings>("setAppstackAttributionParams", options),
  setCleverTapID: (options: { cleverTapID: string | null }) => call("setCleverTapID", options),
  setFBAnonymousID: (options: { fbAnonymousID: string | null }) =>
    call("setFBAnonymousID", options),
  setFirebaseAppInstanceID: (options: { firebaseAppInstanceID: string | null }) =>
    call("setFirebaseAppInstanceID", options),
  setKochavaDeviceID: (options: { kochavaDeviceID: string | null }) =>
    call("setKochavaDeviceID", options),
  setMixpanelDistinctID: (options: { mixpanelDistinctID: string | null }) =>
    call("setMixpanelDistinctID", options),
  setMparticleID: (options: { mparticleID: string | null }) => call("setMparticleID", options),
  setOnesignalID: (options: { onesignalID: string | null }) => call("setOnesignalID", options),
  setOnesignalUserID: (options: { onesignalUserID: string | null }) =>
    call("setOnesignalUserID", options),
  setPostHogUserID: (options: { postHogUserID: string | null }) =>
    call("setPostHogUserID", options),
  setSingularDeviceID: (options: { singularDeviceID: string | null }) =>
    call("setSingularDeviceID", options),
  setTenjinAnalyticsInstallationID: (options: { tenjinAnalyticsInstallationID: string | null }) =>
    call("setTenjinAnalyticsInstallationID", options),
  setMediaSource: (options: { mediaSource: string | null }) => call("setMediaSource", options),
  setCampaign: (options: { campaign: string | null }) => call("setCampaign", options),
  setAdGroup: (options: { adGroup: string | null }) => call("setAdGroup", options),
  setAd: (options: { ad: string | null }) => call("setAd", options),
  setKeyword: (options: { keyword: string | null }) => call("setKeyword", options),
  setCreative: (options: { creative: string | null }) => call("setCreative", options),

  // Paywalls the app draws itself

  /** The language of hosted paywalls, such as `"vi"`. `null` follows the device. */
  overridePreferredUILocale: (options: { locale: string | null }) =>
    call("overridePreferredUILocale", options),
  /** Counts a view of the app's own paywall in RevenueCat's charts. */
  trackCustomPaywallImpression(
    options: {
      paywallId?: string | null;
      offering?: PurchasesOffering | null;
      offeringId?: string | null;
    } = {},
  ): Promise<void> {
    const { paywallId, offering } = options;
    return call("trackCustomPaywallImpression", {
      paywallId,
      offeringId: offering?.identifier ?? options.offeringId,
      presentedOfferingContext: offering?.availablePackages[0]?.presentedOfferingContext,
    });
  },

  // Ad revenue. RevenueCat calls this experimental.

  setAdTrackingEnabled: (options: { enabled: boolean }) => call("setAdTrackingEnabled", options),
  isAdTrackingEnabled: () => call<{ enabled: boolean }>("isAdTrackingEnabled"),
  trackAdLoaded: (event: AdEvent) => call("trackAdLoaded", event),
  trackAdFailedToLoad: (event: AdFailedToLoadEvent) => call("trackAdFailedToLoad", event),
  trackAdDisplayed: (event: AdEvent) => call("trackAdDisplayed", event),
  trackAdOpened: (event: AdEvent) => call("trackAdOpened", event),
  trackAdRevenue: (event: AdRevenueEvent) => call("trackAdRevenue", event),
  trackAdRewardEarnedUnverified: (event: AdEvent & { rewardVerificationEnabled?: boolean }) =>
    call("trackAdRewardEarnedUnverified", event),
  trackRewardedAdPromptShown: (event: RewardedAdPrompt) =>
    call("trackRewardedAdPromptShown", event),
  trackRewardedAdPromptAccepted: (event: RewardedAdPrompt) =>
    call("trackRewardedAdPromptAccepted", event),
  /** Null when the ad unit's rewards cannot be read. */
  getAdRewards: (options: { adUnitId: string }) =>
    call<ConfiguredAdRewards | null>("getAdRewards", options),
  /** The map to give the ad network, so RevenueCat can check the reward. */
  generateRewardVerificationToken: (options: { impressionId: string }) =>
    call<Record<string, unknown> | null>("generateRewardVerificationToken", options),
  pollRewardVerification: (options: { clientTransactionId: string; trackingMetadata?: AdEvent }) =>
    call<Record<string, unknown>>("pollRewardVerification", options),
};
