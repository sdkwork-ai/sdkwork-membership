import { createContext, useContext, useMemo, type ComponentType, type ReactNode } from "react";

import type {
  SdkworkSubscriptionCatalogCheckoutModalProps,
  SdkworkSubscriptionCatalogTranslate,
} from "../subscription-catalog-host";
import type { SdkworkTeamSubscriptionPort } from "./team-subscription-port";

/** Notification sink shared by the shared catalog and the team surface. */
export type SdkworkTeamNotify = (
  message: string,
  tone: "error" | "info" | "success",
) => void;

/**
 * Runtime face the shared team surface needs from the page that mounted it.
 *
 * The page derives every value from its own props, so a host plugs the team
 * surface in once (`team={{ port }}`) instead of re-implementing the container,
 * the seat directory, or the payment hand-off.
 */
export interface SdkworkTeamSurfaceRuntime {
  /** Host implementation of the membership/IAM/order reads. */
  port: SdkworkTeamSubscriptionPort;
  /** Localized lookup: key plus default copy. */
  translate: SdkworkSubscriptionCatalogTranslate;
  /** Sends a signed-out visitor to the host sign-in surface. */
  onLoginRequired: () => void;
  /**
   * Whether the viewer is signed in.
   *
   * A guest may browse the team catalog — plan cards, per-seat prices, seat
   * steppers, and totals come from the public catalog reads — but the
   * organization-scoped overview and the IAM membership list are
   * account-owned: they are never requested for a guest, and every purchase or
   * seat action hands off to `onLoginRequired` instead. Omitted means signed
   * in, so an existing host keeps today's behavior.
   */
  signedIn?: boolean;
  /**
   * Whether the shared surface renders its own organization header (current
   * organization, caller role, subtitle and retry). Hosts that render their own
   * page header — the enterprise console — set this to false. Omitted means
   * shown, so every existing host keeps today's behavior.
   */
  showOrganizationHeader?: boolean;
  /** Toast sink; the page falls back to `console.error` when the host omits it. */
  onNotify: SdkworkTeamNotify;
  /** Host checkout dialog the team seat payment reuses. */
  checkoutModal: ComponentType<SdkworkSubscriptionCatalogCheckoutModalProps>;
  /** BCP 47 tag used for date formatting; the runtime default when omitted. */
  locale?: string;
}

const SdkworkTeamSurfaceContext = createContext<SdkworkTeamSurfaceRuntime | null>(null);

export interface SdkworkTeamSurfaceProviderProps {
  children?: ReactNode;
  value: SdkworkTeamSurfaceRuntime;
}

/**
 * Publishes the page-owned runtime to the team surface components.
 *
 * @param props - the runtime value and the surface children.
 * @returns the provider element.
 */
export function SdkworkTeamSurfaceProvider({
  children,
  value,
}: SdkworkTeamSurfaceProviderProps) {
  const runtime = useMemo<SdkworkTeamSurfaceRuntime>(() => value, [
    value.checkoutModal,
    value.onLoginRequired,
    value.onNotify,
    value.port,
    value.showOrganizationHeader,
    value.signedIn,
    value.translate,
  ]);
  return (
    <SdkworkTeamSurfaceContext.Provider value={runtime}>
      {children}
    </SdkworkTeamSurfaceContext.Provider>
  );
}

/**
 * Reads the page-owned team runtime.
 *
 * @returns the runtime published by {@link SdkworkTeamSurfaceProvider}.
 */
export function useSdkworkTeamSurfaceRuntime(): SdkworkTeamSurfaceRuntime {
  const runtime = useContext(SdkworkTeamSurfaceContext);
  if (runtime === null) {
    throw new Error(
      "Sdkwork team surface used outside SdkworkTeamSurfaceProvider: mount it through SdkworkSubscriptionCatalogPage team prop.",
    );
  }
  return runtime;
}

/**
 * Whether the viewer is signed in.
 *
 * The surface reads this to decide whether it may request the caller's own
 * organization and team subscription; see
 * {@link SdkworkTeamSurfaceRuntime.signedIn}.
 *
 * @returns `true` unless the host published `signedIn: false`.
 */
export function useSdkworkTeamSignedIn(): boolean {
  return useSdkworkTeamSurfaceRuntime().signedIn !== false;
}

/**
 * Localized lookup for the team surface.
 *
 * @returns the copy lookup published by the page.
 */
export function useSdkworkTeamTranslate(): SdkworkSubscriptionCatalogTranslate {
  return useSdkworkTeamSurfaceRuntime().translate;
}

/**
 * Replaces `{{name}}` placeholders in one copy template.
 *
 * The catalog translate contract is `(key, defaultValue) => string`, so
 * interpolation happens here instead of depending on one host i18n library's
 * argument shape.
 *
 * @param template - the resolved copy, placeholders intact.
 * @param values - placeholder values keyed by name.
 * @returns the copy with every supplied placeholder replaced.
 */
export function formatSdkworkTeamCopy(
  template: string,
  values: Readonly<Record<string, number | string>>,
): string {
  return template.replaceAll(
    /\{\{(\w+)\}\}/gu,
    (match, name: string) => {
      const value = values[name];
      return value === undefined ? match : String(value);
    },
  );
}
