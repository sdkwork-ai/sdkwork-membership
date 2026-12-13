/** Operator provisioning input for opening or extending an organization seat subscription. Reuses the sellable team token catalog; `idempotencyKey` makes a retry return the subscription already granted. */
export interface AdminTeamSubscriptionGrantRequest {
  /** IAM organization id being licensed. The backend verifies it belongs to the caller tenant through the IAM directory port. */
  organizationId: string;
  /** Catalog package external id of a sellable team token package. */
  packageId: string;
  /** Licensed seat quantity. On an extension this is the new total and must not drop below the currently assigned seats under the strict policy. */
  seats: string;
  /** Calendar term unit. */
  durationUnit: 'day' | 'month' | 'year';
  /** Positive term length in `durationUnit` steps. Month/year terms end on the same calendar day after the requested number of months, never by a fixed 30/365-day approximation. */
  durationValue: string;
  /** Extend the organization's running term from its current expiry. When false, an already licensed organization is rejected with `team_subscription_already_exists`. */
  extendExisting?: boolean;
  /** Operator note stored in the subscription change log. */
  reason?: string | null;
  /** Client-generated idempotency key. A replay returns the subscription already granted instead of opening a second term. */
  idempotencyKey: string;
}
