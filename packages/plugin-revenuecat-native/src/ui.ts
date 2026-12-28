import type {
  CustomerInfo,
  FlowEvent,
  PAYWALL_RESULT,
  PaywallInteractionEvent,
  PurchasesEntitlementInfo,
  PurchasesError,
  PurchasesOffering,
  PurchasesPackage,
  PurchasesStoreProduct,
  PurchasesStoreTransaction,
} from "@revenuecat/purchases-typescript-internal";
import { call, listen, listenAll, toPurchasesError } from "./bridge.ts";
import type { Unlisten } from "./bridge.ts";

export type CustomVariables = Record<string, string | number | boolean>;

export interface PaywallListener {
  onPurchaseStarted?: (data: { packageBeingPurchased: PurchasesPackage }) => void;
  onPurchaseCompleted?: (data: {
    customerInfo: CustomerInfo;
    storeTransaction: PurchasesStoreTransaction;
  }) => void;
  onPurchaseError?: (data: { error: PurchasesError }) => void;
  onPurchaseCancelled?: () => void;
  onRestoreStarted?: () => void;
  onRestoreCompleted?: (data: { customerInfo: CustomerInfo }) => void;
  onRestoreError?: (data: { error: PurchasesError }) => void;
  onWebCheckoutOpened?: () => void;
  onUrlOpened?: (data: { url: string }) => void;
  onInteraction?: (event: PaywallInteractionEvent) => void;
  onFlowEvent?: (event: FlowEvent) => void;
  /**
   * Runs before the store's sheet opens. The purchase waits until the listener
   * calls `resumable.resume`, with `false` to stop it.
   */
  onPurchaseInitiated?: (data: {
    packageBeingPurchased: PurchasesPackage;
    resumable: { resume: (shouldProceed?: boolean) => Promise<void> };
  }) => void;
}

export type PurchaseLogicResult =
  | { result: "SUCCESS" }
  | { result: "CANCELLATION" }
  | { result: "ERROR"; error?: { message?: string } };

/** For an app that completes its own purchases. */
export interface PurchaseLogic {
  performPurchase: (data: { packageToPurchase: PurchasesPackage }) => Promise<PurchaseLogicResult>;
  performRestore: () => Promise<PurchaseLogicResult>;
}

export interface PresentPaywallOptions {
  /** The current offering when absent. */
  offering?: PurchasesOffering;
  displayCloseButton?: boolean;
  /** iOS only: covers the screen in place of a sheet. Android always covers it. */
  fullScreen?: boolean;
  /** Values for the variables that the paywall's text uses. */
  customVariables?: CustomVariables;
  listener?: PaywallListener;
  purchaseLogic?: PurchaseLogic;
  /** Web only: the email for the receipt. The checkout asks for it otherwise. */
  customerEmail?: string;
}

export interface PaywallResult {
  result: PAYWALL_RESULT;
}

export interface CustomerCenterListener {
  onRestoreStarted?: () => void;
  onRestoreCompleted?: (data: { customerInfo: CustomerInfo }) => void;
  onRestoreFailed?: (data: { error: PurchasesError }) => void;
  onShowingManageSubscriptions?: () => void;
  /** iOS only. */
  onRefundRequestStarted?: (data: { productIdentifier: string }) => void;
  /** iOS only. */
  onRefundRequestCompleted?: (data: {
    productIdentifier: string;
    refundRequestStatus: string;
  }) => void;
  onFeedbackSurveyCompleted?: (data: { feedbackSurveyOptionId: string }) => void;
  onManagementOptionSelected?: (data: { option: string; url: string | null }) => void;
  onCustomActionSelected?: (data: { actionId: string; purchaseIdentifier: string | null }) => void;
  onPromotionalOfferSucceeded?: (data: {
    offerId: string;
    customerInfo: CustomerInfo;
    transaction: PurchasesStoreTransaction;
  }) => void;
}

export type FlowPresentationMode = "DEFAULT" | "MODAL_FULL_SCREEN" | "MODAL_SHEET";

export interface CheckpointResult {
  /** Null when no flow ran. */
  flow: {
    obtainedEntitlements: { entitlementInfo: PurchasesEntitlementInfo }[];
    obtainedProducts: { product: PurchasesStoreProduct }[];
  } | null;
  customer: CustomerInfo;
}

export interface CheckpointError {
  kind: "flowCouldNotBeShown" | "flowActionFailed" | "flowResultSyncFailed";
  code: number;
  message: string;
}

export type CheckpointErrorDialogOutcome =
  | { type: "show"; dialog: { message: string; primaryButtonTitle: string } }
  | { type: "useDefault" }
  | { type: "suppress" };

export interface PaywallPresentationParams {
  checkpointIdentifier: string;
  customVariables: CustomVariables;
  presentationMode: FlowPresentationMode;
  offering: PurchasesOffering;
}

export type PaywallPresentationResult = "CONTINUED" | "CLOSED" | "NAVIGATED_BACK";

export interface CheckpointParams {
  customVariables?: CustomVariables;
  presentationMode?: FlowPresentationMode;
  /** Draws the app's own paywall. It must call `complete` once. */
  paywallPresenter?: (
    params: PaywallPresentationParams,
    complete: (result: PaywallPresentationResult) => void,
  ) => void | Promise<void>;
  errorDialogFactory?: (
    error: CheckpointError,
  ) => CheckpointErrorDialogOutcome | Promise<CheckpointErrorDialogOutcome>;
}

const warn = (error: unknown) => console.warn("[revenuecat-native]", error);
const withError = (heard?: (data: { error: PurchasesError }) => void) =>
  heard && ((data: { error: unknown }) => heard({ error: toPurchasesError(data.error) }));

async function presentPaywall(
  method: "presentPaywall" | "presentPaywallIfNeeded",
  options: PresentPaywallOptions & { requiredEntitlementIdentifier?: string },
): Promise<PaywallResult> {
  const { listener = {}, purchaseLogic: logic, fullScreen, ...rest } = options;
  const { onPurchaseError, onRestoreError, onPurchaseInitiated, ...plain } = listener;

  const answer = async (
    resume: "resumePurchaseLogicPurchase" | "resumePurchaseLogicRestore",
    requestId: string,
    perform: () => Promise<PurchaseLogicResult>,
  ) => {
    const result = await Promise.resolve()
      .then(perform)
      .catch((error: unknown): PurchaseLogicResult => {
        const message = error instanceof Error ? error.message : String(error);
        return { result: "ERROR", error: { message } };
      });
    const message = result.result === "ERROR" ? result.error?.message : undefined;
    await call(resume, { requestId, result: result.result, error: { message } }).catch(warn);
  };

  const stop = await listenAll({
    ...plain,
    onPurchaseError: withError(onPurchaseError),
    onRestoreError: withError(onRestoreError),
    // Absent when the app has no listener: the plugin then answers "proceed".
    onPurchaseInitiated:
      onPurchaseInitiated &&
      ((data: { packageBeingPurchased: PurchasesPackage; requestId: string }) =>
        onPurchaseInitiated({
          packageBeingPurchased: data.packageBeingPurchased,
          resumable: {
            resume: (shouldProceed = true) =>
              call("resumePurchaseInitiated", { requestId: data.requestId, shouldProceed }),
          },
        })),
    onPerformPurchaseRequest:
      logic &&
      ((data: { packageBeingPurchased: PurchasesPackage; requestId: string }) =>
        void answer("resumePurchaseLogicPurchase", data.requestId, () =>
          logic.performPurchase({ packageToPurchase: data.packageBeingPurchased }),
        )),
    onPerformRestoreRequest:
      logic &&
      ((data: { requestId: string }) =>
        void answer("resumePurchaseLogicRestore", data.requestId, () => logic.performRestore())),
  });
  try {
    return await call<PaywallResult>(method, {
      ...rest,
      useFullScreenPresentation: fullScreen ?? false,
      hasPurchaseLogic: logic !== undefined,
    });
  } finally {
    await stop().catch(warn);
  }
}

let calls = 0;

/**
 * Runs the flow that RevenueCat's dashboard puts at a named point of the app.
 * `onPassed` runs when the customer may go on, at once when nothing is set up
 * there. Await the result to stop hearing about it.
 */
async function checkpoint(
  identifier: string,
  onPassed: (result: CheckpointResult) => void,
  params: CheckpointParams = {},
): Promise<Unlisten> {
  const { paywallPresenter, errorDialogFactory, ...rest } = params;
  const callId = `${Date.now()}-${Math.random()}-${++calls}`;
  let activeRequestId: string | null = null;
  let detached = false;
  /** Every checkpoint shares its events, so each one takes only its own. */
  const mine =
    <T extends { callId: string }>(heard: (data: T) => void) =>
    (data: T) => {
      if (!detached && data.callId === callId) heard(data);
    };

  const stop = await listenAll({
    checkpointPassed: mine((data: { callId: string; result: CheckpointResult }) => {
      detached = true;
      void stop().catch(warn);
      onPassed(data.result);
    }),
    checkpointPaywallPresentation:
      paywallPresenter &&
      mine((data: { callId: string; requestId: string; params: PaywallPresentationParams }) => {
        const { requestId } = data;
        activeRequestId = requestId;
        let completed = false;
        const complete = (result: PaywallPresentationResult) => {
          if (completed) return;
          completed = true;
          activeRequestId = null;
          void call("completePaywallPresentation", { requestId, result }).catch(warn);
          if (result === "NAVIGATED_BACK") void stop().catch(warn);
        };
        const shown = { ...data.params, customVariables: data.params.customVariables ?? {} };
        Promise.resolve()
          .then(() => paywallPresenter(shown, complete))
          .catch((error: unknown) => {
            warn(error);
            complete("NAVIGATED_BACK");
          });
      }),
    checkpointErrorDialogRequested:
      errorDialogFactory &&
      mine((data: { callId: string; requestId: string; error: CheckpointError }) => {
        Promise.resolve()
          .then(() => errorDialogFactory(data.error))
          .catch((error: unknown): CheckpointErrorDialogOutcome => {
            warn(error);
            return { type: "useDefault" };
          })
          .then((outcome) => {
            const dialog = outcome.type === "show" && {
              message: outcome.dialog.message,
              buttonTitle: outcome.dialog.primaryButtonTitle,
            };
            return call("resolveErrorDialog", {
              requestId: data.requestId,
              type: outcome.type,
              ...(dialog && { dialog }),
            });
          })
          .catch(warn);
      }),
  });
  try {
    await call("checkpoint", {
      ...rest,
      identifier,
      callId,
      presentationMode: rest.presentationMode ?? "DEFAULT",
      useCustomPresenter: paywallPresenter !== undefined,
      hasErrorDialogFactory: errorDialogFactory !== undefined,
    });
  } catch (error) {
    detached = true;
    await stop().catch(warn);
    throw error;
  }
  return async () => {
    if (!detached) {
      detached = true;
      if (paywallPresenter) await call("detachPaywallPresenter", { callId, activeRequestId });
      if (errorDialogFactory) await call("detachErrorDialogFactory", { callId });
    }
    await stop();
  };
}

/**
 * RevenueCat's hosted screens. iOS and Android have all of them, and the web
 * has the paywalls. macOS has none: draw a paywall from `getOfferings` there.
 */
export const RevenueCatUI = {
  /** Resolves when the paywall closes. */
  presentPaywall: (options: PresentPaywallOptions = {}) =>
    presentPaywall("presentPaywall", options),
  /** Answers `NOT_PRESENTED` when the customer has the entitlement. */
  presentPaywallIfNeeded: (
    options: PresentPaywallOptions & { requiredEntitlementIdentifier: string },
  ) => presentPaywall("presentPaywallIfNeeded", options),
  addPaywallDisplayedListener: (listener: () => void) => listen("paywallDisplayed", listener),
  addPaywallDismissedListener: (listener: () => void) => listen("paywallDismissed", listener),

  /** Resolves when the Customer Center closes. */
  async presentCustomerCenter(options: { listener?: CustomerCenterListener } = {}): Promise<void> {
    const heard = options.listener ?? {};
    const stop = await listenAll({
      customerCenterRestoreStarted: heard.onRestoreStarted,
      customerCenterRestoreCompleted: heard.onRestoreCompleted,
      customerCenterRestoreFailed: withError(heard.onRestoreFailed),
      customerCenterShowingManageSubscriptions: heard.onShowingManageSubscriptions,
      customerCenterRefundRequestStarted: heard.onRefundRequestStarted,
      customerCenterRefundRequestCompleted: heard.onRefundRequestCompleted,
      customerCenterFeedbackSurveyCompleted: heard.onFeedbackSurveyCompleted,
      customerCenterManagementOptionSelected: heard.onManagementOptionSelected,
      customerCenterCustomActionSelected: heard.onCustomActionSelected,
      customerCenterPromotionalOfferSucceeded: heard.onPromotionalOfferSucceeded,
    });
    try {
      await call("presentCustomerCenter");
    } finally {
      await stop().catch(warn);
    }
  },

  /** RevenueCat calls this experimental. iOS and Android only. */
  checkpoint,
};
