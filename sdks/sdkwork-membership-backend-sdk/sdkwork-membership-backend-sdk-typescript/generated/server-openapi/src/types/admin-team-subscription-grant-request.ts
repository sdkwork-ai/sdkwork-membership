/** Operator provisioning input for opening or extending an organization seat subscription without an order or payment. Reuses the sellable team token catalog and the selected package's own billing term (the same term a paid team purchase uses); `idempotencyKey` makes a retry return the subscription already granted. */
export interface AdminTeamSubscriptionGrantRequest {
  /** IAM organization id being licensed. The backend verifies it belongs to the caller tenant through the IAM directory port. */
  organizationId: string;
  /** Catalog package external id of a sellable team token package. */
  packageId: string;
  /** Licensed seat quantity. On an extension this must equal the existing seats_purchased: renew/extend never changes the seat quantity. Seat expansion uses the separate paid `add_seats` action. */
  seats: string;
  /** Extend the organization's running term from its current expiry. When false, an already licensed organization is rejected with `team_subscription_already_exists`. */
  extendExisting?: boolean;
  /** Operator note stored in the subscription change log. */
  reason?: string | null;
  /** Client-generated idempotency key. A replay returns the subscription already granted instead of opening a second term. */
  idempotencyKey: string;
}
