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
 * Seat-management permissions a host has resolved from its own verified
 * session projection.
 *
 * These flags are presentation and request guards only: the owning membership
 * service re-authorizes every seat read and mutation. A host that publishes
 * none of them keeps every seat control and roster read hidden.
 */
export interface SdkworkTeamSeatPermissions {
  readonly read: boolean;
  readonly manage: boolean;
  readonly export: boolean;
  readonly subscriptionRead: boolean;
}

/** Optional host-supplied seat permissions; omitted flags mean false. */
export type SdkworkTeamSeatPermissionInput = Partial<SdkworkTeamSeatPermissions>;

/** The safe default: a host that grants nothing receives no seat access. */
export const SDKWORK_TEAM_NO_SEAT_PERMISSIONS: Readonly<SdkworkTeamSeatPermissions> =
  Object.freeze({ read: false, manage: false, export: false, subscriptionRead: false });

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
  /**
   * Seat permissions resolved by the host from the verified session.
   *
   * Optional and default all false: a host that does not publish seat
   * capabilities keeps the seat directory, the seat policy form and the seat
   * roster reads hidden.
   */
  seatPermissions?: SdkworkTeamSeatPermissionInput;
  /**
   * Explicit opt-in for the seat directory and the IAM roster walk.
   *
   * The roster is still read only when the host also grants seat read or
   * manage permission, so a generic membership read alone never loads it.
   */
  includeSeatRoster?: boolean;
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
    value.includeSeatRoster,
    value.seatPermissions,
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
 * Resolves the host-published seat permissions with an all-false default.
 *
 * @returns the normalized seat permission flags.
 */
export function useSdkworkTeamSeatPermissions(): SdkworkTeamSeatPermissions {
  const { seatPermissions } = useSdkworkTeamSurfaceRuntime();
  return useMemo(() => resolveSdkworkTeamSeatPermissions(seatPermissions), [seatPermissions]);
}

/**
 * Whether the surface may read the seat ledger and the IAM roster.
 *
 * The host must opt in with `includeSeatRoster: true` and also grant seat read
 * or manage permission; every other host keeps the safe default.
 *
 * @returns true only when the roster reads are explicitly allowed.
 */
export function useSdkworkTeamIncludeSeatRoster(): boolean {
  const runtime = useSdkworkTeamSurfaceRuntime();
  const permissions = useSdkworkTeamSeatPermissions();
  return runtime.includeSeatRoster === true && (permissions.read || permissions.manage);
}

/**
 * Normalizes optional host seat permissions into concrete boolean flags.
 *
 * @param input - optional host-published permission flags.
 * @returns the concrete flags, with every omitted flag false.
 */
export function resolveSdkworkTeamSeatPermissions(
  input?: SdkworkTeamSeatPermissionInput,
): SdkworkTeamSeatPermissions {
  if (input === undefined) return SDKWORK_TEAM_NO_SEAT_PERMISSIONS;
  return {
    read: input.read === true,
    manage: input.manage === true,
    export: input.export === true,
    subscriptionRead: input.subscriptionRead === true,
  };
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
