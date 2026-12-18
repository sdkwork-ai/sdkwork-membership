/**
 * Optional organization (team) capability of the shared subscription catalog
 * page.
 *
 * A host that supplies `team` gets the audience switch above the personal hero
 * plus the team seat surface; a host that omits it keeps the personal-only page.
 * The capability carries no transport: the host implements
 * {@link SdkworkTeamSubscriptionPort} with its own generated SDK clients.
 */

import type { SdkworkSubscriptionCatalogTranslate } from "./subscription-catalog-host";
import type {
  SdkworkSubscriptionAudienceLabels,
  SdkworkTeamSeatPermissionInput,
  SdkworkTeamSubscriptionPort,
} from "./team";

export interface SdkworkSubscriptionCatalogTeamProps {
  /** Host implementation of the membership/IAM/order team reads. */
  port: SdkworkTeamSubscriptionPort;
  /** Optional audience-tab copy overrides. */
  labels?: SdkworkSubscriptionAudienceLabels;
  /**
   * Copy lookup for the team surface. Defaults to the page's own translation
   * with the Chinese defaults the package ships.
   */
  translate?: SdkworkSubscriptionCatalogTranslate;
  /** BCP 47 tag used for billing-period dates; the runtime default if absent. */
  locale?: string;
  /**
   * Whether the viewer is signed in.
   *
   * A guest sees the team catalog — plan cards, per-seat prices, seat steppers,
   * and totals, all from the public package reads — and every purchase hands
   * off to the host sign-in surface instead of reaching the order service. The
   * organization-scoped overview and the IAM membership list are never
   * requested for a guest. Omitted means signed in.
   */
  signedIn?: boolean;
  /**
   * Seat permissions resolved by the host from the verified session.
   *
   * Omitted means every seat permission is false: the shared surface keeps the
   * subscription summary and plan cards without loading the seat roster or
   * rendering seat controls.
   */
  seatPermissions?: SdkworkTeamSeatPermissionInput;
  /**
   * Explicit opt-in for the seat directory and the IAM roster walk.
   *
   * Even with this flag the roster is read only when `seatPermissions` grants
   * seat read or manage; the safe default is false.
   */
  includeSeatRoster?: boolean;
}
