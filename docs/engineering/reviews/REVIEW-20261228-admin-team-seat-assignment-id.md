# Review — Admin team seat assignment id and backend SDK policy operation

- Date: `2026-12-28`
- Scope: `sdkwork-membership` backend admin seat contract and generated backend TypeScript SDK.

## Changes

- `AdminTeamSeatItem` now serializes `assignmentId` (membership seat-assignment row id), matching the app `TeamSeatAssignment` usage-attainment key. `list_admin_team_seats` and `admin_team_seat_item_from_assignment` populate it.
- Backend OpenAPI authority marks `assignmentId` required on `AdminTeamSeatItem`; materialized OpenAPI and generated TypeScript SDK are updated through the canonical generator.
- Renamed backend org seat-policy operation id `teamSeatPolicy.update` to `teamSeats.policy.update` (same operation id as the app surface) so the backend SDK generator emits both `teamSeats.policy.update` and `teamSeatPolicies.update`; previously the department-policy allocation update was missing from the generated backend SDK due to the namespace collision.
- Source-level schema/SDK regression assertions added in `membership_sqlx_standard.rs`; live admin seat test asserts `assignmentId` is populated.
