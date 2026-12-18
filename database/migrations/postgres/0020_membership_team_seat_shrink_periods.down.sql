-- sdkwork:migration
-- id: 0020_membership_team_seat_shrink_periods
-- engine: postgres
-- module: sdkwork-membership
-- purpose: Reverse only the additive future-period receipt table.

BEGIN;

DROP TABLE IF EXISTS membership_team_seat_shrink_period;

COMMIT;
