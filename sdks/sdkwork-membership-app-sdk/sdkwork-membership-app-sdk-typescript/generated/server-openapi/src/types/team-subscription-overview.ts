/** Organization (team) subscription overview with membership-owned facts only. The latest bound/unbound team subscription is reported even after it expires: `status='expired'` with `seatsUsed` still counting the retained `suspended` assignments and `seatsAvailable` reflecting only unoccupied licensed capacity, so the surface can show the expiry reason instead of silently freeing the pool. `hasSubscription=false` is a normal 200 response for an organization with no team subscription at all. A platform/personal session (no organization, or the platform organization `0`) is also a normal 200 response: it answers the caller's unbound team subscription with an empty `organizationId` and `organizationBindingStatus='unbound'`, and never `403 organization_scope_required`. Organization identity, the viewer's role, and member license counts are IAM facts composed by the caller. */
export interface TeamSubscriptionOverview {
  /** IAM organization id resolved from the authenticated principal, never from a request header. Empty when the answer is the caller's unbound subscription (a team subscription bought before an organization was chosen). */
  organizationId: string;
  /** Organization binding lifecycle of the reported subscription. `unbound` means the buyer paid for team seats before choosing an organization: seats cannot be assigned until `POST /team/subscription/bind` binds the subscription to an organization. Absent when the caller has no team subscription. */
  organizationBindingStatus?: 'bound' | 'unbound';
  hasSubscription: boolean;
  subscriptionId?: string;
  /** Catalog plan id as served by `GET /plans` (the plan rank). */
  planId?: string;
  planName?: string;
  planRank?: string;
  status?: string;
  startsAt?: string;
  expiresAt?: string;
  seatsPurchased: number;
  seatsUsed: number;
  seatsAvailable: number;
  /** Readable stored policy. `flex_overflow` is a legacy read-only value: new assignments are always capped at seatsPurchased and a policy update may not enable it. */
  seatPolicy: 'strict' | 'flex_overflow';
  autoAssignSeat: boolean;
  /** Occupied / purchased ratio; null (N/A) when seatsPurchased is zero. */
  utilization: number | null;
  dataUpdatedAt: string | null;
  /** Optimistic-lock version of the underlying team subscription row, for version-guarded mutations such as seat shrink (`expectedVersion`). `0` when the caller has no team subscription; always a decimal string on the wire. */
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
