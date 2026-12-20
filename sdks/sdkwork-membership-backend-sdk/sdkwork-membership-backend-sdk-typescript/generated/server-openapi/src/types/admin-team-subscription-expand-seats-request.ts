/** Operator input for adding licensed seats to a running organization team subscription without an order or payment. `seats` is the number of ADDITIONAL seats; the backend records the same prorated current-cycle team-Credit obligation the paid add_seats action produces. */
export interface AdminTeamSubscriptionExpandSeatsRequest {
  /** IAM organization id whose running team subscription is expanded. The backend verifies it belongs to the caller tenant through the IAM directory port. */
  organizationId: string;
  /** Number of additional seats to license (not the new total). Must be positive and keep the total at or below the current team term seat ceiling. */
  seats: string;
  /** Operator note stored in the seat-purchase change log. */
  reason?: string | null;
  /** Client-generated idempotency key scoped to the tenant and organization. A replay returns the subscription already expanded without adding seats or issuing a second Credit obligation. */
  idempotencyKey: string;
}
