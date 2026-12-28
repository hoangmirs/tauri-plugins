import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { afterEach, beforeEach, test } from "node:test";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { platform, Purchases, RevenueCatUI } from "./index.ts";

type Payload = Record<string, any>;
const IPHONE = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X)";
const MAC = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)";

/** Each SDK call as [method, args], in order. */
let calls: [string, Payload][];
let heard: Map<number, { event: string; send: (data: unknown) => void }>;
let answer: (method: string, args: Payload) => unknown;

function browser(userAgent: string, maxTouchPoints = 0) {
  const value = { userAgent, maxTouchPoints };
  Object.defineProperty(globalThis, "navigator", { value, configurable: true });
}

function emit(event: string, data: unknown) {
  for (const one of heard.values()) if (one.event === event) one.send(data);
}

const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

beforeEach(() => {
  Object.assign(globalThis, { window: globalThis, isTauri: true });
  browser(IPHONE, 5);
  calls = [];
  heard = new Map();
  answer = () => null;
  mockIPC(async (command, payload) => {
    const args = payload as Payload;
    const name = command.replace("plugin:revenuecat-native|", "");
    if (name === "listen") {
      const { event, handler } = args;
      heard.set(handler.id, { event, send: handler.onmessage });
      return null;
    }
    if (name === "unlisten") return void heard.delete(args.id);
    assert.equal(name, "call");
    calls.push([args.method, args.args]);
    return answer(args.method, args.args);
  });
});

afterEach(() => clearMocks());

test("each web view names its platform", () => {
  assert.equal(platform(), "ios");
  browser(MAC);
  assert.equal(platform(), "macos");
  browser(MAC, 5);
  assert.equal(platform(), "ios", "an iPad says it is a Mac");
  browser("Mozilla/5.0 (Linux; Android 16; Pixel 9)", 5);
  assert.equal(platform(), "android");
  browser("Mozilla/5.0 (Windows NT 10.0; Win64; x64)");
  assert.equal(platform(), "web");
  browser(IPHONE, 5);
  Object.assign(globalThis, { isTauri: false });
  assert.equal(platform(), "web", "a phone's own browser");
});

test("a call sends its method and arguments, and answers the result", async () => {
  answer = () => ({ customerInfo: { originalAppUserId: "u" }, created: true });
  const result = await Purchases.logIn({ appUserID: "u" });
  assert.deepEqual(calls, [["logIn", { appUserID: "u" }]]);
  assert.equal(result.created, true);
});

test("a cancelled purchase rejects as an Error the app can read", async () => {
  answer = () =>
    Promise.reject({ code: "1", message: "Cancelled", info: { readableErrorCode: "C" } });
  await assert.rejects(Purchases.restorePurchases(), (error: any) => {
    assert.ok(error instanceof Error);
    assert.equal(error.userCancelled, true);
    assert.equal(error.readableErrorCode, "C");
    return true;
  });
});

test("the plugin's own errors keep their code", async () => {
  answer = () => Promise.reject({ code: "UNSUPPORTED_PLATFORM", message: "no" });
  await assert.rejects(Purchases.showManageSubscriptions(), { code: "UNSUPPORTED_PLATFORM" });
});

test("a customer listener hears until it stops", async () => {
  const seen: unknown[] = [];
  const stop = await Purchases.addCustomerInfoUpdateListener((info) => seen.push(info));
  emit("customerInfoUpdated", { customerInfo: 1 });
  await stop();
  emit("customerInfoUpdated", { customerInfo: 2 });
  assert.deepEqual(seen, [1]);
});

test("a promoted purchase starts only when the app says so", async () => {
  let promoted: any;
  await Purchases.addPromotedPurchaseListener((one) => (promoted = one));
  emit("promotedProductReady", { callId: "c", productIdentifier: "p" });
  assert.equal(promoted.productIdentifier, "p");
  assert.deepEqual(calls, []);
  await promoted.purchase();
  assert.deepEqual(calls, [["startPromotedPurchase", { callId: "c" }]]);
});

test("a paywall runs its listener, then drops it", async () => {
  const seen: string[] = [];
  answer = async (method) => {
    if (method !== "presentPaywall") return null;
    emit("onPurchaseInitiated", { packageBeingPurchased: {}, requestId: "r" });
    emit("onPurchaseError", { error: { code: 2, message: "Store" } });
    await settle();
    return { result: "CANCELLED" };
  };
  const result = await RevenueCatUI.presentPaywall({
    fullScreen: true,
    listener: {
      onPurchaseInitiated: ({ resumable }) => void resumable.resume(false),
      onPurchaseError: ({ error }) => seen.push(`${error.code} ${error.message}`),
    },
  });
  assert.equal(result.result, "CANCELLED");
  assert.deepEqual(seen, ["2 Store"]);
  assert.deepEqual(calls, [
    ["presentPaywall", { useFullScreenPresentation: true, hasPurchaseLogic: false }],
    ["resumePurchaseInitiated", { requestId: "r", shouldProceed: false }],
  ]);
  assert.equal(heard.size, 0);
});

test("purchase logic that throws answers an error, so the paywall goes on", async () => {
  answer = async (method) => {
    if (method !== "presentPaywall") return null;
    emit("onPerformPurchaseRequest", { packageBeingPurchased: {}, requestId: "a" });
    emit("onPerformRestoreRequest", { requestId: "b" });
    await settle();
    return { result: "CANCELLED" };
  };
  await RevenueCatUI.presentPaywall({
    purchaseLogic: {
      performPurchase: () => {
        throw new Error("no server");
      },
      performRestore: async () => ({ result: "SUCCESS" }),
    },
  });
  const byId = Object.fromEntries(calls.slice(1).map(([method, args]) => [args.requestId, [method, args.result, args.error.message]]));
  assert.deepEqual(byId, {
    a: ["resumePurchaseLogicPurchase", "ERROR", "no server"],
    b: ["resumePurchaseLogicRestore", "SUCCESS", undefined],
  });
});

test("a paywall that fails to open leaves no listener", async () => {
  answer = () => Promise.reject({ code: "NO_SCREEN", message: "x" });
  const listener = { onPurchaseCancelled: () => {} };
  await assert.rejects(RevenueCatUI.presentPaywall({ listener }), { code: "NO_SCREEN" });
  assert.equal(heard.size, 0);
});

test("a checkpoint takes only its own events, and passes once", async () => {
  const passed: unknown[] = [];
  await RevenueCatUI.checkpoint("export", (result) => passed.push(result));
  const { callId } = calls[0]![1];
  emit("checkpointPassed", { callId: "another", result: 0 });
  emit("checkpointPassed", { callId, result: 1 });
  emit("checkpointPassed", { callId, result: 2 });
  await settle();
  assert.deepEqual(passed, [1]);
  assert.equal(heard.size, 0);
});

test("a checkpoint's presenter and dialog answer the native side", async () => {
  const stop = await RevenueCatUI.checkpoint("export", () => {}, {
    paywallPresenter: () => Promise.reject(new Error("no paywall")),
    errorDialogFactory: () => ({
      type: "show",
      dialog: { message: "Try later", primaryButtonTitle: "OK" },
    }),
  });
  const { callId } = calls[0]![1];
  const warn = console.warn;
  console.warn = () => {};
  emit("checkpointErrorDialogRequested", { callId, requestId: "d", error: {} });
  emit("checkpointPaywallPresentation", { callId, requestId: "p", params: {} });
  await settle();
  console.warn = warn;
  const rest = Object.fromEntries(calls.slice(1));
  assert.deepEqual(rest.resolveErrorDialog, {
    requestId: "d",
    type: "show",
    dialog: { message: "Try later", buttonTitle: "OK" },
  });
  assert.deepEqual(rest.completePaywallPresentation, { requestId: "p", result: "NAVIGATED_BACK" });
  await stop();
});

// The native sides must know every method the package calls. A method missing
// there compiles, and fails only when a customer taps.
test("Swift and Kotlin know every method", () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), "utf8");
  const crate = "../../../crates/tauri-plugin-revenuecat-native";
  const kotlin = `${crate}/android/src/main/java/dev/hoangmirs/revenuecat`;
  const used = new Set(
    [...(read("purchases.ts") + read("ui.ts")).matchAll(/\bcall(?:<[^()]*>)?\(\s*"(\w+)"/g)].map(
      (match) => match[1]!,
    ),
  );
  for (const more of [
    "presentPaywall",
    "presentPaywallIfNeeded",
    "resumePurchaseLogicPurchase",
    "resumePurchaseLogicRestore",
  ]) {
    used.add(more);
  }
  assert.ok(used.size > 100, `found only ${used.size} methods`);
  const swift = read(`${crate}/ios/Sources/Calls.swift`) + read(`${crate}/ios/Sources/Screens.swift`);
  const android = read(`${kotlin}/Calls.kt`) + read(`${kotlin}/Screens.kt`);
  const missing = (source: string) => [...used].filter((name) => !source.includes(`"${name}"`));
  assert.deepEqual(missing(swift), [], "add these to Calls.swift or Screens.swift");
  assert.deepEqual(missing(android), [], "add these to Calls.kt or Screens.kt");
});
