-- WorkBuddy Enterprise team (organization) catalog seed for tenant 100001.
--
-- Product baseline: docs/product/prd/PRD-workbuddy-seat-management.md in
-- sdkwork-enterprise-admin, sections 4.1, 4.5 and 4.6.
--
-- WorkBuddy Enterprise is a new team plan family. The existing Team
-- Starter/Growth/Scale plans and packages in 002_team_catalog.sql are a
-- separate family and remain untouched, including their legacy seat points.
--
-- Published per-seat prices in CNY for one billing period:
--   * Flagship (智能体办公套件): 198 / month, 2,376 / year, minimum 1 seat.
--     A single-month one-time variant uses the existing `once` billing
--     contract at the same 198 monthly per-seat price.
--   * Dedicated: 316 / month, 3,792 / year, minimum 100 seats.
--
-- Every package carries the shared monthly seat-Credit policy explicitly:
--   seat_credit_monthly_amount = 2000 and
--   seat_credit_policy_version = 'workbuddy-enterprise-2026-12'.
-- These packages intentionally publish seat_points_amount = 0 / point_amount =
-- 0: the monthly policy is fulfilled through the team credit ledger, and the
-- captured term's monthly policy suppresses the legacy per-purchase points
-- grant. Existing team packages keep their old seat_points_amount values.
--
-- seat_max = 10000 is the maximum allowed by
-- ck_membership_package_seat_bounds (seat_min >= 1, seat_max >= seat_min,
-- seat_max <= 10000); the PRD gives no upper bound. The flagship never allows
-- fewer than 1 seat and the dedicated edition never allows fewer than 100.
--
-- Catalogue external ids are the numeric ids used by the app API and team
-- checkout: 901-903 for the WorkBuddy package groups, 911-915 for its packages.
-- They continue after the existing 001/002/003 catalog ranges (up to 811) so
-- no plan, package group or package reference collides.
--
-- Display text (name/description/title) is intentionally not part of the
-- conflict update sets: it is owned by the locale overlay files
-- (seeds/locales/<locale>/001_catalog_locale.sql). Re-running this base seed
-- must not revert a localized WorkBuddy catalog back to the English fallback.

INSERT INTO membership_plan (
  id, tenant_id, organization_id, category, audience, plan_no, plan_code, name, rank, description, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-workbuddy-enterprise-flagship', '100001', '0', 'token', 'team', 'workbuddy-enterprise-flagship', 'workbuddy_enterprise_flagship', 'WorkBuddy Enterprise Flagship', 21, 'WorkBuddy Enterprise flagship (agent office suite): shared VPC team workspace with 2,000 team-shared Credits per seat per month.', 21, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-workbuddy-enterprise-dedicated', '100001', '0', 'token', 'team', 'workbuddy-enterprise-dedicated', 'workbuddy_enterprise_dedicated', 'WorkBuddy Enterprise Dedicated', 22, 'WorkBuddy Enterprise dedicated edition: dedicated VPC team workspace (100 seats minimum) with 2,000 team-shared Credits per seat per month.', 22, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  rank = EXCLUDED.rank,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_version (
  id, tenant_id, organization_id, plan_id, version_no, title, description, lifecycle_status, effective_from, published_at, created_at, updated_at
) VALUES
  ('plan-workbuddy-enterprise-flagship-v1', '100001', '0', 'plan-workbuddy-enterprise-flagship', 'v1', 'WorkBuddy Enterprise Flagship', 'WorkBuddy Enterprise flagship (agent office suite): shared VPC team workspace with 2,000 team-shared Credits per seat per month.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-workbuddy-enterprise-dedicated-v1', '100001', '0', 'plan-workbuddy-enterprise-dedicated', 'v1', 'WorkBuddy Enterprise Dedicated', 'WorkBuddy Enterprise dedicated edition: dedicated VPC team workspace (100 seats minimum) with 2,000 team-shared Credits per seat per month.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  lifecycle_status = EXCLUDED.lifecycle_status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_package_group (
  id, tenant_id, organization_id, category, audience, external_id, group_no, name, description, billing_cycle, duration_days, display_channel, sort_weight, status, created_at, updated_at
) VALUES
  ('package-group-workbuddy-enterprise-monthly', '100001', '0', 'token', 'team', 901, 'workbuddy-enterprise-monthly', 'WorkBuddy Enterprise monthly', 'Recurring monthly, per seat', 'month', 30, 'all', 21, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-group-workbuddy-enterprise-annual', '100001', '0', 'token', 'team', 902, 'workbuddy-enterprise-annual', 'WorkBuddy Enterprise annual', 'Recurring yearly, per seat', 'year', 365, 'all', 22, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-group-workbuddy-enterprise-single', '100001', '0', 'token', 'team', 903, 'workbuddy-enterprise-single', 'WorkBuddy Enterprise single month', 'One-time month, per seat, no auto-renewal', 'once', 30, 'all', 23, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  external_id = EXCLUDED.external_id,
  billing_cycle = EXCLUDED.billing_cycle,
  duration_days = EXCLUDED.duration_days,
  display_channel = EXCLUDED.display_channel,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_package (
  id, tenant_id, organization_id, category, audience, external_id, package_no, package_group_id, plan_id, plan_version_id, sku_id,
  name, description, price_amount, original_price_amount, currency_code, price_unit, seat_min, seat_max, seat_points_amount,
  point_amount, duration_days, recurrence_cycle, sort_weight, recommended, status, tags,
  seat_credit_monthly_amount, seat_credit_policy_version, created_at, updated_at
) VALUES
  ('package-workbuddy-enterprise-flagship-monthly', '100001', '0', 'token', 'team', 911, 'workbuddy-enterprise-flagship-monthly', 'package-group-workbuddy-enterprise-monthly', 'plan-workbuddy-enterprise-flagship', 'plan-workbuddy-enterprise-flagship-v1', 'sku-workbuddy-enterprise-flagship-monthly',
   'WorkBuddy Enterprise Flagship - monthly', 'Per seat, billed monthly. Includes 2,000 team-shared Credits per seat per month.', '198', NULL, 'CNY', 'seat', 1, 10000, 0,
   0, 30, 'month', 21, 0, 'active', '["workbuddy","enterprise","team","seat","flagship","monthly"]'::jsonb,
   2000, 'workbuddy-enterprise-2026-12', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-workbuddy-enterprise-flagship-annual', '100001', '0', 'token', 'team', 912, 'workbuddy-enterprise-flagship-annual', 'package-group-workbuddy-enterprise-annual', 'plan-workbuddy-enterprise-flagship', 'plan-workbuddy-enterprise-flagship-v1', 'sku-workbuddy-enterprise-flagship-annual',
   'WorkBuddy Enterprise Flagship - annual', 'Per seat, billed yearly. Includes 2,000 team-shared Credits per seat per month.', '2376', NULL, 'CNY', 'seat', 1, 10000, 0,
   0, 365, 'year', 21, 0, 'active', '["workbuddy","enterprise","team","seat","flagship","annual"]'::jsonb,
   2000, 'workbuddy-enterprise-2026-12', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-workbuddy-enterprise-flagship-single', '100001', '0', 'token', 'team', 913, 'workbuddy-enterprise-flagship-single', 'package-group-workbuddy-enterprise-single', 'plan-workbuddy-enterprise-flagship', 'plan-workbuddy-enterprise-flagship-v1', 'sku-workbuddy-enterprise-flagship-single',
   'WorkBuddy Enterprise Flagship - single month', 'Per seat, one month, no auto-renewal. Includes 2,000 team-shared Credits per seat per month.', '198', NULL, 'CNY', 'seat', 1, 10000, 0,
   0, 30, 'once', 21, 0, 'active', '["workbuddy","enterprise","team","seat","flagship","single"]'::jsonb,
   2000, 'workbuddy-enterprise-2026-12', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-workbuddy-enterprise-dedicated-monthly', '100001', '0', 'token', 'team', 914, 'workbuddy-enterprise-dedicated-monthly', 'package-group-workbuddy-enterprise-monthly', 'plan-workbuddy-enterprise-dedicated', 'plan-workbuddy-enterprise-dedicated-v1', 'sku-workbuddy-enterprise-dedicated-monthly',
   'WorkBuddy Enterprise Dedicated - monthly', 'Per seat, billed monthly. Requires at least 100 seats. Includes 2,000 team-shared Credits per seat per month.', '316', NULL, 'CNY', 'seat', 100, 10000, 0,
   0, 30, 'month', 22, 0, 'active', '["workbuddy","enterprise","team","seat","dedicated","monthly"]'::jsonb,
   2000, 'workbuddy-enterprise-2026-12', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-workbuddy-enterprise-dedicated-annual', '100001', '0', 'token', 'team', 915, 'workbuddy-enterprise-dedicated-annual', 'package-group-workbuddy-enterprise-annual', 'plan-workbuddy-enterprise-dedicated', 'plan-workbuddy-enterprise-dedicated-v1', 'sku-workbuddy-enterprise-dedicated-annual',
   'WorkBuddy Enterprise Dedicated - annual', 'Per seat, billed yearly. Requires at least 100 seats. Includes 2,000 team-shared Credits per seat per month.', '3792', NULL, 'CNY', 'seat', 100, 10000, 0,
   0, 365, 'year', 22, 0, 'active', '["workbuddy","enterprise","team","seat","dedicated","annual"]'::jsonb,
   2000, 'workbuddy-enterprise-2026-12', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  external_id = EXCLUDED.external_id,
  package_no = EXCLUDED.package_no,
  package_group_id = EXCLUDED.package_group_id,
  plan_id = EXCLUDED.plan_id,
  plan_version_id = EXCLUDED.plan_version_id,
  sku_id = EXCLUDED.sku_id,
  price_amount = EXCLUDED.price_amount,
  original_price_amount = EXCLUDED.original_price_amount,
  currency_code = EXCLUDED.currency_code,
  price_unit = EXCLUDED.price_unit,
  seat_min = EXCLUDED.seat_min,
  seat_max = EXCLUDED.seat_max,
  seat_points_amount = EXCLUDED.seat_points_amount,
  duration_days = EXCLUDED.duration_days,
  recurrence_cycle = EXCLUDED.recurrence_cycle,
  sort_weight = EXCLUDED.sort_weight,
  recommended = EXCLUDED.recommended,
  status = EXCLUDED.status,
  tags = EXCLUDED.tags,
  seat_credit_monthly_amount = EXCLUDED.seat_credit_monthly_amount,
  seat_credit_policy_version = EXCLUDED.seat_credit_policy_version,
  updated_at = EXCLUDED.updated_at;
