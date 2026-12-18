# Team seat-shrink future paid-period handling

The membership owner previously rejected any shrink when a future prepaid period
existed, because lowering `membership_subscription.seats_purchased` would
reduce capacity in all periods without a frozen refund/credit plan.

`TeamSubscriptionShrinkCommand` now accepts `handlingRef` plus
`futurePeriods[{periodId, sourceOrderId, targetSeats}]` (both optional at the
wire; `handlingRef` is required when the list is non-empty). The order owner
has already frozen the refund quote and obligations for exactly those paid
future periods. Membership only confirms and records the authorized handling:

- the future period set is every active/pending-activation period after the
  current period that is contiguous to the current period end and reaches
  `membership_subscription.expires_at`;
- each listed period/source order matches the period's immutable
  `membership_team_term`, and every listed target equals the command target;
- the exact set must be supplied — missing, extra or mismatched entries fail
  before any subscription update;
- `membership_team_seat_shrink_period` rows are inserted in the same
  transaction and immutable shrink receipt as the `seats_purchased` update;
- receipt replay returns the same future periods and handling reference.

Membership does not compute or move money. The order owner's frozen quote lines
and per-line obligations remain the refund authority. Because seat capacity is
subscription-wide, the single `seats_purchased` update applies to the current
and all confirmed future periods; the new table records the period-specific
confirmation. An equal-target request remains an idempotent no-op and records no
future handling. Migration `0020_membership_team_seat_shrink_periods` adds the
table. Existing 0018/0019/0020 rollback metadata uses the framework-required
`-- rollback: down-migration` token.

Verification: membership DB-framework gate passes; the new
`team_seat_renewal_live_postgres` case
`shrink_confirms_and_records_future_paid_period_handling_with_idempotent_receipt`
passes and covers missing-plan rejection, atomic confirmation, row contents and
idempotent replay.
