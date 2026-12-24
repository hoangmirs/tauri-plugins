// By path: the package's `browser` entry is a UMD file marked as a module, so a
// bundler that follows it finds no exports and every web call fails.
import { PurchasesCommon } from "@revenuecat/purchases-js-hybrid-mappings/dist/index.js";
import type { Args } from "./bridge.ts";

// The browser's side, on RevenueCat's web SDK. `bridge.ts` loads this file only
// when it runs there, so a phone build never loads the web SDK.

const VERSION = "0.1.0-alpha.1";

const heard = new Map<string, Set<(data: unknown) => void>>();
let lastCustomer: unknown;

export function listen(event: string, listener: (data: unknown) => void): () => void {
  const set = heard.get(event) ?? new Set();
  heard.set(event, set.add(listener));
  if (event === "customerInfoUpdated" && lastCustomer) listener({ customerInfo: lastCustomer });
  return () => void set.delete(listener);
}

function emit(event: string, data: unknown): void {
  heard.get(event)?.forEach((listener) => listener(data));
}

/** The web SDK has no listener for this, so each call that changes it tells. */
function customer(customerInfo: unknown): void {
  lastCustomer = customerInfo;
  emit("customerInfoUpdated", { customerInfo });
}

const sdk = () => PurchasesCommon.getInstance();
const text = (value: unknown) => (typeof value === "string" ? value : undefined);
const object = (value: unknown) => (value ?? {}) as Args;
/** An object without its empty fields, which the web SDK reads as given. */
const given = <T extends object>(fields: T) =>
  Object.fromEntries(Object.entries(fields).filter(([, value]) => value != null)) as {
    [K in keyof T]: NonNullable<T[K]>;
  };

async function presentPaywall(args: Args) {
  if (args.hasPurchaseLogic) throw unsupported("purchaseLogic");
  const offering = object(args.offering);
  const first = object((offering.availablePackages as unknown[] | undefined)?.[0]);
  const result = await sdk().presentPaywall(
    given({
      requiredEntitlementIdentifier: text(args.requiredEntitlementIdentifier),
      offeringIdentifier: text(offering.identifier),
      presentedOfferingContext: first.presentedOfferingContext as Args | undefined,
      customerEmail: text(args.customerEmail),
      onInteraction: (event: unknown) => emit("onInteraction", event),
      onFlowEvent: (event: unknown) => emit("onFlowEvent", event),
    }),
  );
  if (result === "PURCHASED") customer(await sdk().getCustomerInfo());
  return { result: result === "USER_CANCELLED" ? "CANCELLED" : result };
}

const methods: Record<string, (args: Args) => unknown> = {
  configure({ apiKey, appUserID }) {
    lastCustomer = undefined;
    PurchasesCommon.configure({
      apiKey: String(apiKey),
      appUserId: text(appUserID),
      flavor: "tauri",
      flavorVersion: VERSION,
    });
  },
  isConfigured: () => ({ isConfigured: PurchasesCommon.isConfigured() }),
  setLogLevel: ({ level }) => PurchasesCommon.setLogLevel(String(level)),
  setLogHandler: () =>
    PurchasesCommon.setLogHandler((logLevel, message) => emit("log", { logLevel, message })),
  setProxyURL: ({ url }) => PurchasesCommon.setProxyUrl(text(url) ?? null),
  canMakePayments: () => ({ canMakePayments: true }),

  getCustomerInfo: async () => ({ customerInfo: await sdk().getCustomerInfo() }),
  // The web SDK keeps no copy of the customer.
  invalidateCustomerInfoCache: () => {},
  getAppUserID: () => ({ appUserID: sdk().getAppUserId() }),
  isAnonymous: () => ({ isAnonymous: sdk().isAnonymous() }),
  async logIn({ appUserID }) {
    const result = await sdk().logIn(String(appUserID));
    customer(result.customerInfo);
    return result;
  },
  async logOut() {
    const customerInfo = await sdk().logOut();
    customer(customerInfo);
    return { customerInfo };
  },

  getOfferings: () => sdk().getOfferings(),
  getCurrentOfferingForPlacement: ({ placementIdentifier }) =>
    sdk().getCurrentOfferingForPlacement(String(placementIdentifier)),
  async purchasePackage(args) {
    const aPackage = object(args.aPackage);
    const result = await sdk().purchasePackage({
      packageIdentifier: String(aPackage.identifier),
      presentedOfferingContext: object(aPackage.presentedOfferingContext),
      ...given({
        customerEmail: text(args.customerEmail),
        selectedLocale: text(args.selectedLocale),
      }),
    });
    customer(result.customerInfo);
    return result;
  },
  presentPaywall,
  presentPaywallIfNeeded: presentPaywall,

  getVirtualCurrencies: async () => ({ virtualCurrencies: await sdk().getVirtualCurrencies() }),
  getCachedVirtualCurrencies: () => ({
    cachedVirtualCurrencies: sdk().getCachedVirtualCurrencies(),
  }),
  invalidateVirtualCurrenciesCache: () => sdk().invalidateVirtualCurrenciesCache(),

  setAttributes: (attributes) => sdk().setAttributes(attributes as Record<string, string | null>),
  setEmail: ({ email }) => sdk().setEmail(text(email) ?? null),
  setPhoneNumber: ({ phoneNumber }) => sdk().setPhoneNumber(text(phoneNumber) ?? null),
  setDisplayName: ({ displayName }) => sdk().setDisplayName(text(displayName) ?? null),
};

const EARLY = new Set(["configure", "isConfigured", "setLogLevel", "setLogHandler", "setProxyURL"]);

const unsupported = (method: string) => ({
  code: "UNSUPPORTED_PLATFORM",
  message: `${method} does not work on the web`,
});

export async function run(method: string, args: Args): Promise<unknown> {
  const found = Object.hasOwn(methods, method) ? methods[method] : undefined;
  if (!found) throw unsupported(method);
  if (!EARLY.has(method) && !PurchasesCommon.isConfigured()) {
    throw { code: "NOT_CONFIGURED", message: `Call configure before ${method}` };
  }
  return found(args);
}
