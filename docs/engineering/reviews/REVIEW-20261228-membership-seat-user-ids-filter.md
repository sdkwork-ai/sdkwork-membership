# REVIEW-20261228 Membership seat user_ids projection filter

## Background

The enterprise-admin team seat assign dialog walked every occupied seat page and every blacklist
page to determine which visible roster candidates already held a seat or were blacklisted. The
dialog now sends the current roster page's user ids and receives only the matching facts.

## API changes

- `GET /app/v3/api/memberships/team/seats`: optional `user_ids` (comma-separated, deduplicated,
  max 200 items), applied within the existing resolved organization/management scope.
- `GET /app/v3/api/memberships/team/seat_blacklist`: the same `user_ids` projection filter; SQL
  filters before pagination.

## Implementation

- `crates/sdkwork-routes-membership-app-api/src/router.rs`: parses and bounds `user_ids`, forwards
  to store queries.
- `crates/sdkwork-membership-repository-sqlx/src/types.rs`: query fields.
- `crates/sdkwork-membership-repository-sqlx/src/postgres.rs`: combines requested ids with the
  existing visibility/search restriction in the seat count/page SQL.
- `crates/sdkwork-membership-repository-sqlx/src/team_seat_claims.rs`: SQL `user_ids` filter on
  blacklist loading.
- App OpenAPI and generated TypeScript SDK updated (`teamSeats.list` / `teamSeatBlacklist.list`).
- Existing repository/test struct literals updated with `user_ids: None`; router unit test covers
  CSV parsing, blank input and the 200-id bound.

## Validation

- `node --test --test-reporter=spec --experimental-strip-types tests/static/*.test.mjs` ran; two
  pre-existing unrelated static failures remain (public route security seed and PC manifest
  envBindings).
- Enterprise-admin consumer validation: `teamSubscriptionService.test.mjs` 26/26,
  `teamSubscriptionPages.ui.test.tsx` 58/58; typecheck own=0.
- `cargo check -p sdkwork-membership-repository-sqlx --lib` and
  `cargo check -p sdkwork-routes-membership-app-api --lib` both passed (only pre-existing warnings);
  the router filter now maps invalid `user_ids` to `ApiProblem` bad-request with the
  `invalid_seat_filter` reason instead of a domain-error mismatch.
  Live Postgres repository tests remain to be run with a migrated database.
