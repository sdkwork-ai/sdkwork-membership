-- Angel membership (investment qualification) and enterprise qualification seed
-- for tenant 100001.
--
-- Angel membership is a distinct audience from personal and team:
--   * `audience = 'angel'` and `category = 'investment'`
--   * buying a package grants the angel-investor qualification (and, on higher
--     tiers, co-invest / lead-invest rights) instead of a compute membership
--   * `gift_quota_amount` is the optional gifted platform quota and defaults to
--     0, so the entry tier gives no quota at all
--   * multiple tiers are modeled as separate plans (rank 10/11/12) sold through
--     annual (`year`) and single-payment (`once`) packages
--
-- Enterprise plans keep their seats/pricing from 002_team_catalog.sql and gain
-- real benefit quotas plus organization qualifications here.
--
-- Locale-specific display text is applied afterwards by
-- seeds/locales/<locale>/001_catalog_locale.sql.

-- ---------------------------------------------------------------------------
-- 1. Qualification catalog.
-- ---------------------------------------------------------------------------
INSERT INTO membership_qualification_definition (
  id, uuid, tenant_id, organization_id, qualification_code, name,
  qualification_type, description, status, created_at, updated_at
) VALUES
  ('qualification-definition-angel-investor-qualification', NULL, '100001', '0', 'angel_investor_qualification', 'Angel investor qualification', 'investor', 'Grants the holder the right to participate as an angel investor in platform-hosted investment rounds.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-angel-co-invest-right', NULL, '100001', '0', 'angel_co_invest_right', 'Co-investment right', 'investor', 'Allows the holder to co-invest alongside the platform lead investor in selected rounds.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-angel-lead-invest-right', NULL, '100001', '0', 'angel_lead_invest_right', 'Lead-investment right', 'investor', 'Allows the holder to initiate and lead a platform-hosted investment round.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-enterprise-workspace-admin', NULL, '100001', '0', 'enterprise_workspace_admin', 'Enterprise workspace administration', 'enterprise', 'Organization owners can administer workspace members, seats, and billing contacts.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-enterprise-sso', NULL, '100001', '0', 'enterprise_sso', 'Single sign-on (SSO)', 'enterprise', 'Organization members can sign in through the organization identity provider.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-enterprise-invoice', NULL, '100001', '0', 'enterprise_invoice', 'Enterprise invoicing', 'enterprise', 'Organization purchases are eligible for consolidated enterprise invoicing.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-enterprise-audit-log', NULL, '100001', '0', 'enterprise_audit_log', 'Audit log export', 'enterprise', 'Organization administrators can export the subscription and seat audit trail.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-enterprise-dedicated-support', NULL, '100001', '0', 'enterprise_dedicated_support', 'Dedicated success manager', 'service', 'A named success manager handles the organization account and escalations.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (tenant_id, organization_id, qualification_code) DO UPDATE SET
  name = EXCLUDED.name,
  qualification_type = EXCLUDED.qualification_type,
  description = EXCLUDED.description,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 2. Angel plans: three qualification tiers.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan (
  id, tenant_id, organization_id, category, audience, plan_no, plan_code, name, rank,
  gift_quota_amount, description, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-angel-observer', '100001', '0', 'investment', 'angel', 'angel-observer', 'angel_observer', 'Angel Observer', 10, 0, 'Entry angel membership. Purchases the angel-investor qualification only; no gift quota is included by default.', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead', '100001', '0', 'investment', 'angel', 'angel-lead', 'angel_lead', 'Angel Lead', 11, 20000, 'Angel membership with co-investment rights and a configurable 20,000 platform quota gift.', 21, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner', '100001', '0', 'investment', 'angel', 'angel-partner', 'angel_partner', 'Angel Partner', 12, 100000, 'Top angel membership with lead-investment rights and a configurable 100,000 platform quota gift.', 22, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  rank = EXCLUDED.rank,
  gift_quota_amount = EXCLUDED.gift_quota_amount,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_version (
  id, tenant_id, organization_id, plan_id, version_no, title, description,
  lifecycle_status, effective_from, published_at, created_at, updated_at
) VALUES
  ('plan-angel-observer-v1', '100001', '0', 'plan-angel-observer', 'v1', 'Angel Observer', 'Entry angel membership: investor qualification only, no gift quota.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1', '100001', '0', 'plan-angel-lead', 'v1', 'Angel Lead', 'Angel membership with co-investment rights and a quota gift.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1', '100001', '0', 'plan-angel-partner', 'v1', 'Angel Partner', 'Angel membership with lead-investment rights and a quota gift.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  title = EXCLUDED.title,
  description = EXCLUDED.description,
  lifecycle_status = EXCLUDED.lifecycle_status,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 3. Angel plan qualifications.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan_qualification (
  id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
  qualification_code, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-angel-observer-v1-qualification-1', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-qualification-1', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-qualification-2', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-co-invest-right', 'angel_co_invest_right', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-1', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-2', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-co-invest-right', 'angel_co_invest_right', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-3', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-lead-invest-right', 'angel_lead_invest_right', 3, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  qualification_id = EXCLUDED.qualification_id,
  qualification_code = EXCLUDED.qualification_code,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 4. Angel package groups and packages (annual + single payment).
-- ---------------------------------------------------------------------------
INSERT INTO membership_package_group (
  id, tenant_id, organization_id, category, audience, external_id, group_no, name,
  description, billing_cycle, duration_days, display_channel, sort_weight, status,
  created_at, updated_at
) VALUES
  ('package-group-angel-annual', '100001', '0', 'investment', 'angel', 701, 'angel-annual', 'Angel annual', 'Annual qualification, renews yearly', 'year', 365, 'all', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-group-angel-once', '100001', '0', 'investment', 'angel', 702, 'angel-once', 'Angel single payment', 'One-year qualification, no auto-renewal', 'once', 365, 'all', 21, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
  id, tenant_id, organization_id, category, audience, external_id, package_no,
  package_group_id, plan_id, plan_version_id, sku_id, name, description,
  price_amount, original_price_amount, currency_code, price_unit, seat_min, seat_max,
  seat_points_amount, point_amount, duration_days, recurrence_cycle, sort_weight,
  recommended, status, tags, created_at, updated_at
) VALUES
  ('package-angel-observer-annual', '100001', '0', 'investment', 'angel', 711, 'angel-observer-annual', 'package-group-angel-annual', 'plan-angel-observer', 'plan-angel-observer-v1', 'sku-angel-observer-annual',
   'Angel Observer - annual', 'Angel-investor qualification, annual renewal, no gift quota.', '9800', '12800', 'CNY', 'package', 1, 1, 0, 0, 365, 'year', 10, 0, 'active', '["angel","qualification","annual"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-observer-once', '100001', '0', 'investment', 'angel', 712, 'angel-observer-once', 'package-group-angel-once', 'plan-angel-observer', 'plan-angel-observer-v1', 'sku-angel-observer-once',
   'Angel Observer - single payment', 'Angel-investor qualification for one year, no auto-renewal, no gift quota.', '12800', '12800', 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 10, 0, 'active', '["angel","qualification","once"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-lead-annual', '100001', '0', 'investment', 'angel', 713, 'angel-lead-annual', 'package-group-angel-annual', 'plan-angel-lead', 'plan-angel-lead-v1', 'sku-angel-lead-annual',
   'Angel Lead - annual', 'Investor + co-investment rights, annual renewal, 20,000 quota gift.', '39800', '49800', 'CNY', 'package', 1, 1, 0, 0, 365, 'year', 11, 1, 'active', '["angel","qualification","annual","recommended"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-lead-once', '100001', '0', 'investment', 'angel', 714, 'angel-lead-once', 'package-group-angel-once', 'plan-angel-lead', 'plan-angel-lead-v1', 'sku-angel-lead-once',
   'Angel Lead - single payment', 'Investor + co-investment rights for one year, 20,000 quota gift.', '49800', '49800', 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 11, 1, 'active', '["angel","qualification","once","recommended"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-partner-annual', '100001', '0', 'investment', 'angel', 715, 'angel-partner-annual', 'package-group-angel-annual', 'plan-angel-partner', 'plan-angel-partner-v1', 'sku-angel-partner-annual',
   'Angel Partner - annual', 'Investor + co-investment + lead rights, annual renewal, 100,000 quota gift.', '198000', '238000', 'CNY', 'package', 1, 1, 0, 0, 365, 'year', 12, 0, 'active', '["angel","qualification","annual","lead"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-partner-once', '100001', '0', 'investment', 'angel', 716, 'angel-partner-once', 'package-group-angel-once', 'plan-angel-partner', 'plan-angel-partner-v1', 'sku-angel-partner-once',
   'Angel Partner - single payment', 'Investor + co-investment + lead rights for one year, 100,000 quota gift.', '238000', '238000', 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 12, 0, 'active', '["angel","qualification","once","lead"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
  duration_days = EXCLUDED.duration_days,
  recurrence_cycle = EXCLUDED.recurrence_cycle,
  sort_weight = EXCLUDED.sort_weight,
  recommended = EXCLUDED.recommended,
  status = EXCLUDED.status,
  tags = EXCLUDED.tags,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 5. Enterprise benefit + qualification completion.
--
-- Team plans already grant display benefits and per-seat points via
-- `seat_points_amount`; they now also declare real quota benefits (multiplied
-- by purchased seats by fulfillment) and organization qualifications.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan_benefit (
  id, tenant_id, organization_id, plan_id, plan_version_id, benefit_id, benefit_code,
  grant_quantity, grant_period, usage_policy, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-team-starter-v1-benefit-ai-quota', '100001', '0', 'plan-team-starter', 'plan-team-starter-v1', 'seed-benefit-ai-quota', 'ai_quota', '1000', 'membership_period', 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-starter-v1-benefit-speed-up', '100001', '0', 'plan-team-starter', 'plan-team-starter-v1', 'seed-benefit-priority-speed-up', 'priority_speed_up', '20', 'membership_period', 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-growth-v1-benefit-ai-quota', '100001', '0', 'plan-team-growth', 'plan-team-growth-v1', 'seed-benefit-ai-quota', 'ai_quota', '3000', 'membership_period', 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-growth-v1-benefit-speed-up', '100001', '0', 'plan-team-growth', 'plan-team-growth-v1', 'seed-benefit-priority-speed-up', 'priority_speed_up', '100', 'membership_period', 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-benefit-ai-quota', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'seed-benefit-ai-quota', 'ai_quota', '10000', 'membership_period', 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-benefit-speed-up', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'seed-benefit-priority-speed-up', 'priority_speed_up', '500', 'membership_period', 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  grant_quantity = EXCLUDED.grant_quantity,
  grant_period = EXCLUDED.grant_period,
  usage_policy = EXCLUDED.usage_policy,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_qualification (
  id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
  qualification_code, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-team-starter-v1-qualification-1', '100001', '0', 'plan-team-starter', 'plan-team-starter-v1', 'qualification-definition-enterprise-workspace-admin', 'enterprise_workspace_admin', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-starter-v1-qualification-2', '100001', '0', 'plan-team-starter', 'plan-team-starter-v1', 'qualification-definition-enterprise-invoice', 'enterprise_invoice', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-growth-v1-qualification-1', '100001', '0', 'plan-team-growth', 'plan-team-growth-v1', 'qualification-definition-enterprise-workspace-admin', 'enterprise_workspace_admin', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-growth-v1-qualification-2', '100001', '0', 'plan-team-growth', 'plan-team-growth-v1', 'qualification-definition-enterprise-invoice', 'enterprise_invoice', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-growth-v1-qualification-3', '100001', '0', 'plan-team-growth', 'plan-team-growth-v1', 'qualification-definition-enterprise-sso', 'enterprise_sso', 3, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-growth-v1-qualification-4', '100001', '0', 'plan-team-growth', 'plan-team-growth-v1', 'qualification-definition-enterprise-audit-log', 'enterprise_audit_log', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-qualification-1', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'qualification-definition-enterprise-workspace-admin', 'enterprise_workspace_admin', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-qualification-2', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'qualification-definition-enterprise-invoice', 'enterprise_invoice', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-qualification-3', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'qualification-definition-enterprise-sso', 'enterprise_sso', 3, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-qualification-4', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'qualification-definition-enterprise-audit-log', 'enterprise_audit_log', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-team-scale-v1-qualification-5', '100001', '0', 'plan-team-scale', 'plan-team-scale-v1', 'qualification-definition-enterprise-dedicated-support', 'enterprise_dedicated_support', 5, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  qualification_id = EXCLUDED.qualification_id,
  qualification_code = EXCLUDED.qualification_code,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;
