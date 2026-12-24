import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { PurchasesCommon } from "@revenuecat/purchases-js-hybrid-mappings/dist/index.js";
import { Purchases, RevenueCatUI } from "./index.ts";

test("a bundler gets the file that has exports", () => {
  const source = readFileSync(new URL("web.ts", import.meta.url), "utf8");
  assert.match(source, /"@revenuecat\/purchases-js-hybrid-mappings\/dist\/index\.js"/);
});

// No `isTauri` here, so every call takes the browser's side.

const asked: unknown[] = [];
let configured = false;
const fake = {
  getAppUserId: () => "u",
  getCustomerInfo: async () => ({ id: "now" }),
  logIn: async () => ({ customerInfo: { id: "in" }, created: false }),
  purchasePackage: async (params: unknown) => {
    asked.push(params);
    return { productIdentifier: "p", customerInfo: { id: "bought" } };
  },
  presentPaywall: async (params: unknown) => {
    asked.push(params);
    return "USER_CANCELLED";
  },
  getOfferings: async () => {
    throw { code: "10", message: "Network", info: {} };
  },
};
Object.assign(PurchasesCommon, {
  configure: (options: unknown) => void (asked.push(options), (configured = true)),
  isConfigured: () => configured,
  getInstance: () => fake,
});

const pack = { identifier: "$rc_monthly", presentedOfferingContext: { offeringIdentifier: "o" } };

test("the web side", async () => {
  await assert.rejects(Purchases.getAppUserID(), { code: "NOT_CONFIGURED" });
  await Purchases.configure({ apiKey: "k", appUserID: null });
  const { version } = JSON.parse(readFileSync(new URL("../package.json", import.meta.url), "utf8"));
  assert.deepEqual(asked.pop(), {
    apiKey: "k",
    appUserId: undefined,
    flavor: "tauri",
    flavorVersion: version,
  });
  assert.deepEqual(await Purchases.getAppUserID(), { appUserID: "u" });

  const seen: unknown[] = [];
  const stop = await Purchases.addCustomerInfoUpdateListener((info) => seen.push(info));
  await Purchases.logIn({ appUserID: "u" });
  await Purchases.purchasePackage({ aPackage: pack as never, selectedLocale: "vi" });
  assert.deepEqual(asked.pop(), {
    packageIdentifier: "$rc_monthly",
    presentedOfferingContext: { offeringIdentifier: "o" },
    selectedLocale: "vi",
  });
  assert.deepEqual(seen, [{ id: "in" }, { id: "bought" }]);
  await stop();
  await Purchases.addCustomerInfoUpdateListener((info) => seen.push(info));
  assert.equal(seen.length, 3, "a late listener hears the last customer");

  assert.deepEqual(await RevenueCatUI.presentPaywall(), { result: "CANCELLED" });
  await assert.rejects(Purchases.getOfferings(), (error: any) => {
    assert.ok(error instanceof Error);
    assert.equal(error.code, "10");
    return true;
  });
  await assert.rejects(Purchases.restorePurchases(), { code: "UNSUPPORTED_PLATFORM" });
  await assert.rejects(RevenueCatUI.presentCustomerCenter(), { code: "UNSUPPORTED_PLATFORM" });
});
