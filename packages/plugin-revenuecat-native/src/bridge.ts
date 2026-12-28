import { Channel, invoke, isTauri } from "@tauri-apps/api/core";
import { normalizePurchasesError } from "@revenuecat/purchases-typescript-internal";
import type { PurchasesError } from "@revenuecat/purchases-typescript-internal";

export type Platform = "ios" | "android" | "macos" | "web";
export type Args = Record<string, unknown>;
export type Unlisten = () => Promise<void>;

/**
 * Where purchases happen for this copy of the app. Each store has its own
 * RevenueCat key, so pass this to your key table. Tauri on Windows and Linux
 * answers `"web"`, because RevenueCat's web SDK sells there.
 */
export function platform(): Platform {
  if (!isTauri()) return "web";
  const { userAgent, maxTouchPoints } = navigator;
  if (/Android/.test(userAgent)) return "android";
  if (/iPhone|iPad|iPod/.test(userAgent)) return "ios";
  // An iPad's web view says it is a Mac. No Mac has a touch screen.
  if (/Macintosh/.test(userAgent)) return maxTouchPoints > 1 ? "ios" : "macos";
  return "web";
}

// On `globalThis`: two copies of this module in one page are still one page.
// With an id each, the native side would read the second as a reload.
const PAGE = Symbol.for("tauri-plugin-revenuecat-native:page");
function page(): string {
  const shared = globalThis as { [PAGE]?: string };
  return (shared[PAGE] ??= `${Date.now()}-${Math.random()}`);
}

const web = () => import("./web.ts");

/** Runs one SDK method. Rejects with an `Error` that is also a `PurchasesError`. */
export async function call<T = void>(method: string, args: object = {}): Promise<T> {
  try {
    if (platform() === "web") return (await (await web()).run(method, args as Args)) as T;
    return await invoke<T>("plugin:revenuecat-native|call", { page: page(), method, args });
  } catch (error) {
    throw toError(error);
  }
}

export async function listen<T>(event: string, heard: (data: T) => void): Promise<Unlisten> {
  if (platform() === "web") {
    const stop = (await web()).listen(event, heard as (data: unknown) => void);
    return async () => stop();
  }
  const handler = new Channel<T>(heard);
  await invoke("plugin:revenuecat-native|listen", { page: page(), event, handler });
  return () => invoke("plugin:revenuecat-native|unlisten", { page: page(), id: handler.id });
}

/** Starts every listener, or none: the ones that started stop when one fails. */
export async function listenAll(
  events: Record<string, ((data: never) => void) | undefined>,
): Promise<Unlisten> {
  const stops: Unlisten[] = [];
  const stop = async () => void (await Promise.all(stops.splice(0).map((one) => one())));
  try {
    for (const [event, heard] of Object.entries(events)) {
      if (heard) stops.push(await listen(event, heard));
    }
  } catch (error) {
    await stop();
    throw error;
  }
  return stop;
}

export function toError(raw: unknown): Error {
  if (raw instanceof Error) return normalizePurchasesError(raw) as Error;
  const { message, ...rest } =
    typeof raw === "object" && raw !== null ? (raw as Args) : { message: raw };
  const text = typeof message === "string" ? message : "The call failed";
  return normalizePurchasesError(Object.assign(new Error(text), rest)) as Error;
}

/** The SDK's own error map, as an event carries it. */
export const toPurchasesError = (raw: unknown) => toError(raw) as Error & PurchasesError;
