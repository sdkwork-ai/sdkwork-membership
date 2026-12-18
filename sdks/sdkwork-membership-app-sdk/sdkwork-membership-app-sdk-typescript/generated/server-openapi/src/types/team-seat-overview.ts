export interface TeamSeatOverview {
  organizationId: string;
  hasSubscription: boolean;
  managementScope: 'all_organization' | 'departments';
  inScopeSeatsUsed: number;
  organizationSeatsAvailable: number;
  /** A non-sensitive hint that an organization-wide policy exists; details are absent. */
  hasOrganizationPolicy: boolean;
  canManagePolicies: boolean;
  canExport: boolean;
  seatsPurchased: number;
  seatsUsed: number;
  /** Occupied / purchased ratio; null (N/A) when seatsPurchased is zero. */
  utilization: number | null;
  dataUpdatedAt: string | null;
  /** Optimistic-lock version of the underlying team subscription row, for version-guarded mutations such as seat shrink (`expectedVersion`). `0` when the organization has no team subscription; always a decimal string on the wire. */
  subscriptionVersion: string;
  /** Lifecycle status of the underlying team subscription row; null when there is no subscription. */
  subscriptionStatus: string | null;
  /** Expiry of the underlying team subscription row; null when absent or no subscription. */
  subscriptionExpiresAt: string | null;
  /** Account-owned service availability read for new seat occupancy. `available`: usable Token Bank Credits exist; `byok`: explicit account BYOK policy; `unavailable`: no usable Credits and no BYOK; `unknown`: availability read could not be completed; `null` when no availability port is wired or no subscription exists. Non-sensitive; restricted readers receive it. */
  serviceAvailability: 'available' | 'byok' | 'unavailable' | 'unknown' | null;
  /** Stable reason when serviceAvailability is `unavailable` or `unknown`; null otherwise. */
  serviceUnavailableReason: string | null;
  allocationBlocked: boolean;
  anomalyCode: 'seats_purchased_zero' | 'seats_over_capacity' | null;
}
