-- sdkwork:migration
-- id: 0030_membership_private_board_rank_fix_and_benefits
-- engine: postgres
-- module: membership
-- purpose: Fix the private board rank collision that mixed angel-investor
--   benefits (exit round and co-investment) into the board catalog, and
--   align board benefits with the industry peer-advisory model: an online
--   peer group for Essential, private-coaching vocabulary, no brand-content
--   benefit, explicit no-financing positioning, and board-only benefit
--   codes for every tier.
-- reversible: false
-- rollback: forward-fix
-- safety: board ranks are referenced by the app catalog and plan benefits
--   may already be attached to orders; do not automate a destructive down
--   path. Re-run the idempotent upserts after resolving lock contention.
-- transactional: true
-- lock: lightweight
-- lock_timeout: 2s
-- statement_timeout: 30s
-- backfill: none; updates only the canonical tenant 100001 board catalog.
-- rewrite_expectation: upserts the three board plans, versions, groups and
--   packages and replaces the plan benefits of the three board plans.
-- replication_impact: catalog rows only; no subscription or entitlement
--   rows are created, changed or deleted.
-- cancellation: rerun the idempotent upserts after lock contention.
-- recovery: resolve the reported lock/statement timeout and rerun.

BEGIN;

SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '30s';

-- Benefit definitions for tier-specific entitlements.
INSERT INTO membership_benefit_definition (
  id, uuid, tenant_id, organization_id, benefit_code, name, benefit_type,
  value_unit, measurement_type, description, status, created_at, updated_at
) VALUES
  ('benefit-definition-angel-exit-round', NULL, '100001', '0', 'angel_exit_round', 'Exit option round', 'service', 'round', 'text', 'The financing round at which the holder may exit the angel membership position; exit is an option, not a forced redemption.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-angel-next-round-co-invest', NULL, '100001', '0', 'angel_next_round_co_invest', 'Next-round co-investment', 'service', 'eligibility', 'text', 'Whether the tier may co-invest in the next financing round.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-angel-priority-repurchase', NULL, '100001', '0', 'angel_priority_repurchase', 'Company priority repurchase', 'service', 'eligibility', 'text', 'Whether the company holds a priority repurchase right over the angel interest.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-community-access', NULL, '100001', '0', 'private_board_community_access', 'Private board community access', 'service', 'access', 'eligibility', 'Join the private board community and its verified member network.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-closed-door', NULL, '100001', '0', 'private_board_closed_door', 'Private board closed-door sessions', 'service', 'session', 'text', 'Private board closed-door sessions and topical salons; the number of sessions depends on the membership tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-peer-advisory', NULL, '100001', '0', 'private_board_peer_advisory', 'Peer advisory', 'service', 'session', 'text', 'Peer advisory with other private board members, delivered according to the membership tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-resource-network', NULL, '100001', '0', 'private_board_resource_network', 'Resource network', 'service', 'network', 'text', 'Resource introductions and member network access; the scope depends on the membership tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-dedicated-service', NULL, '100001', '0', 'private_board_dedicated_service', 'Dedicated member service', 'service', 'service', 'text', 'A named membership manager or advisor for the private board account, with tier-specific service levels.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-online-salon', NULL, '100001', '0', 'private_board_online_salon', 'Private board online salons', 'service', 'session', 'text', 'Six online closed-door member salons per membership year, with recordings.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-summit-seat', NULL, '100001', '0', 'private_board_summit_seat', 'Annual summit seats', 'service', 'seat', 'text', 'Seats to the annual private board summit; transferable inside the member organization with approval.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-peer-group', NULL, '100001', '0', 'private_board_peer_group', 'Peer advisory board group', 'service', 'session', 'text', 'A fixed peer board group of 8 to 12 members meeting six to eight times per membership year; group mode and cadence depend on the tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-executive-group', NULL, '100001', '0', 'private_board_executive_group', 'Vision peer board group and private dinners', 'service', 'session', 'text', 'A peer board group exclusive to 8 to 10 Vision members, meeting six times per membership year with private dinners.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-city-salon', NULL, '100001', '0', 'private_board_city_salon', 'Company visits and city closed-door sessions', 'service', 'session', 'text', 'Company visits and city closed-door sessions for peer learning and in-depth discussion.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-deep-visit', NULL, '100001', '0', 'private_board_deep_visit', 'Deep company visits', 'service', 'visit', 'text', 'Two deep company visits per membership year for Vision members.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-private-advisory', NULL, '100001', '0', 'private_board_private_advisory', 'One-to-one private board coaching', 'service', 'session', 'text', 'One-to-one sessions with a private board coach or specialist; session count and duration depend on the tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-enterprise-workshop', NULL, '100001', '0', 'private_board_enterprise_workshop', 'Core team strategy workshop', 'service', 'workshop', 'text', 'A one-day strategy workshop for the member core team of 6 to 10 people.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-resource-requests', NULL, '100001', '0', 'private_board_resource_requests', 'Resource requests', 'service', 'request', 'text', 'Resource requests posted to the private board network.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-resource-matching', NULL, '100001', '0', 'private_board_resource_matching', 'Curated introductions', 'service', 'match', 'text', 'Curated one-to-one introductions arranged by the membership team.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-deep-matching', NULL, '100001', '0', 'private_board_deep_matching', 'Deep resource follow-through', 'service', 'follow_up', 'text', 'Extended resource follow-through with at least three follow-ups and a written next step.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-executive-guest', NULL, '100001', '0', 'private_board_executive_guest', 'Executive guest seats', 'service', 'seat', 'text', 'Two observer seats for member executives at designated in-person sessions.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('benefit-definition-private-board-brand-feature', NULL, '100001', '0', 'private_board_brand_feature', 'Member brand feature', 'service', 'feature', 'text', 'One reviewed member story or insight feature per membership year; reach and conversion are not guaranteed.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (tenant_id, organization_id, benefit_code) DO UPDATE SET
  name = EXCLUDED.name,
  benefit_type = EXCLUDED.benefit_type,
  value_unit = EXCLUDED.value_unit,
  measurement_type = EXCLUDED.measurement_type,
  description = EXCLUDED.description,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 5. Private board memberships: Essential / Navigator / Vision.
--
-- All three tiers share one verified community and differ by service depth.
-- Every tier is a 365-day one-time package with no gifted platform quota.
-- Locale-specific names and descriptions are applied afterwards by
-- seeds/locales/<locale>/001_catalog_locale.sql. Display quantities are
-- carried on each plan benefit so the catalog can render tier differences.
--
-- Ranks 19/20/21 are reserved for the private board audience. The app benefits
-- endpoint is keyed by plan rank, and other audiences use ranks in the 10-13
-- range, so a shared rank would mix their benefit lists into the board page.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan (
  id, tenant_id, organization_id, category, audience, plan_no, plan_code, name,
  rank, gift_quota_amount, max_members, description, sort_weight, status,
  created_at, updated_at
) VALUES
  ('plan-board-essential', '100001', '0', 'community', 'board', 'board-essential', 'board_essential', 'Private Board · Essential', 19, 0, 150, 'Private Board Essential: an online peer advisory group, six online salons, an annual summit seat, resource requests, and weekday member service.', 29, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board', '100001', '0', 'community', 'board', 'board-member', 'board_member', 'Private Board · Navigator', 20, 0, 50, 'Private Board Navigator: a fixed peer advisory group, two private coaching sessions, four company visits and city closed-door sessions, curated introductions, and a dedicated member manager.', 30, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision', '100001', '0', 'community', 'board', 'board-vision', 'board_vision', 'Private Board · Vision', 21, 0, 20, 'Private Board Vision: an exclusive peer advisory group, six private coaching sessions, a core team workshop, deep company visits, and priority resource follow-through.', 31, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  plan_no = EXCLUDED.plan_no,
  plan_code = EXCLUDED.plan_code,
  name = EXCLUDED.name,
  rank = EXCLUDED.rank,
  gift_quota_amount = EXCLUDED.gift_quota_amount,
  max_members = EXCLUDED.max_members,
  description = EXCLUDED.description,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_version (
  id, tenant_id, organization_id, plan_id, version_no, title, description,
  lifecycle_status, effective_from, published_at, created_at, updated_at
) VALUES
  ('plan-board-essential-v1', '100001', '0', 'plan-board-essential', 'v1', 'Private Board · Essential', 'An online peer advisory group, online salons, summit seat, and resource requests for founders entering the private board network.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1', '100001', '0', 'plan-board', 'v1', 'Private Board · Navigator', 'A fixed peer advisory group, private coaching, company visits and city sessions, curated introductions, and a dedicated member manager.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1', '100001', '0', 'plan-board-vision', 'v1', 'Private Board · Vision', 'An exclusive peer advisory group, senior coaching, a core team workshop, deep company visits, and deep resource follow-through.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  title = EXCLUDED.title,
  description = EXCLUDED.description,
  lifecycle_status = EXCLUDED.lifecycle_status,
  updated_at = EXCLUDED.updated_at;

DELETE FROM membership_plan_qualification
WHERE plan_id IN ('plan-board-essential', 'plan-board', 'plan-board-vision');

DELETE FROM membership_plan_benefit
WHERE plan_id IN ('plan-board-essential', 'plan-board', 'plan-board-vision');

INSERT INTO membership_plan_qualification (
  id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
  qualification_code, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-board-essential-v1-qualification-1', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'qualification-definition-private-board-member', 'private_board_member', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-essential-v1-qualification-2', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-qualification-1', '100001', '0', 'plan-board', 'plan-board-v1', 'qualification-definition-private-board-member', 'private_board_member', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-qualification-2', '100001', '0', 'plan-board', 'plan-board-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-qualification-1', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'qualification-definition-private-board-member', 'private_board_member', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-qualification-2', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  qualification_id = EXCLUDED.qualification_id,
  qualification_code = EXCLUDED.qualification_code,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_plan_benefit (
  id, tenant_id, organization_id, plan_id, plan_version_id, benefit_id, benefit_code,
  grant_quantity, grant_period, usage_policy, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-board-essential-v1-benefit-community', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-essential-v1-benefit-online-salon', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'benefit-definition-private-board-online-salon', 'private_board_online_salon', '6场/年', NULL, 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-essential-v1-benefit-peer-group', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'benefit-definition-private-board-peer-group', 'private_board_peer_group', '8–10人，6次/年（线上）', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-essential-v1-benefit-summit-seat', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'benefit-definition-private-board-summit-seat', 'private_board_summit_seat', '1席/年', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-essential-v1-benefit-resource-requests', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'benefit-definition-private-board-resource-requests', 'private_board_resource_requests', '4次/年', NULL, 'included', 14, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-essential-v1-benefit-dedicated-service', '100001', '0', 'plan-board-essential', 'plan-board-essential-v1', 'benefit-definition-private-board-dedicated-service', 'private_board_dedicated_service', '工作日24小时内响应', NULL, 'included', 15, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-community', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-online-salon', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-online-salon', 'private_board_online_salon', '6场/年', NULL, 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-summit-seat', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-summit-seat', 'private_board_summit_seat', '2席/年', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-peer-group', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-peer-group', 'private_board_peer_group', '10–12人，8次/年', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-city-salon', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-city-salon', 'private_board_city_salon', '4场/年', NULL, 'included', 14, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-private-advisory', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-private-advisory', 'private_board_private_advisory', '2次/年（每次2小时）', NULL, 'included', 15, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-resource-requests', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-resource-requests', 'private_board_resource_requests', '不限次', NULL, 'included', 16, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-resource-matching', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-resource-matching', 'private_board_resource_matching', '2次/年', NULL, 'included', 17, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-v1-benefit-dedicated-service', '100001', '0', 'plan-board', 'plan-board-v1', 'benefit-definition-private-board-dedicated-service', 'private_board_dedicated_service', '专属会员经理，4小时内响应', NULL, 'included', 18, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-community', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-online-salon', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-online-salon', 'private_board_online_salon', '6场/年', NULL, 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-summit-seat', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-summit-seat', 'private_board_summit_seat', '4席/年', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-executive-group', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-executive-group', 'private_board_executive_group', '8–10人，6次/年', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-city-salon', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-city-salon', 'private_board_city_salon', '6场/年', NULL, 'included', 14, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-deep-visit', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-deep-visit', 'private_board_deep_visit', '2次/年', NULL, 'included', 15, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-private-advisory', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-private-advisory', 'private_board_private_advisory', '6次/年（4次首席+2次专项）', NULL, 'included', 16, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-enterprise-workshop', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-enterprise-workshop', 'private_board_enterprise_workshop', '1次/年（1天，6–10人）', NULL, 'included', 17, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-resource-requests', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-resource-requests', 'private_board_resource_requests', '不限次', NULL, 'included', 18, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-resource-matching', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-resource-matching', 'private_board_resource_matching', '6次/年', NULL, 'included', 19, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-deep-matching', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-deep-matching', 'private_board_deep_matching', '2次/年', NULL, 'included', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-executive-guest', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-executive-guest', 'private_board_executive_guest', '2席（各2次指定活动）', NULL, 'included', 21, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-board-vision-v1-benefit-dedicated-service', '100001', '0', 'plan-board-vision', 'plan-board-vision-v1', 'benefit-definition-private-board-dedicated-service', 'private_board_dedicated_service', '首席会员顾问/管家，2小时内响应', NULL, 'included', 22, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  benefit_id = EXCLUDED.benefit_id,
  benefit_code = EXCLUDED.benefit_code,
  grant_quantity = EXCLUDED.grant_quantity,
  grant_period = EXCLUDED.grant_period,
  usage_policy = EXCLUDED.usage_policy,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

INSERT INTO membership_package_group (
  id, tenant_id, organization_id, category, audience, external_id, group_no, name,
  description, billing_cycle, duration_days, display_channel, sort_weight, status,
  created_at, updated_at
) VALUES
  ('package-group-board-essential-annual', '100001', '0', 'community', 'board', 802, 'board-essential-annual', 'Private Board · Essential (Annual)', 'One-year Essential private board membership', 'once', 365, 'all', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-group-board-annual', '100001', '0', 'community', 'board', 801, 'board-annual', 'Private Board · Navigator (Annual)', 'One-year Navigator private board membership', 'once', 365, 'all', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-group-board-vision-annual', '100001', '0', 'community', 'board', 803, 'board-vision-annual', 'Private Board · Vision (Annual)', 'One-year Vision private board membership', 'once', 365, 'all', 30, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  external_id = EXCLUDED.external_id,
  group_no = EXCLUDED.group_no,
  name = EXCLUDED.name,
  description = EXCLUDED.description,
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
  ('package-board-essential-annual', '100001', '0', 'community', 'board', 812, 'board-essential-annual', 'package-group-board-essential-annual', 'plan-board-essential', 'plan-board-essential-v1', 'sku-board-essential-annual', 'Private Board · Essential (Annual)', 'One-year Essential private board membership: online peer advisory group, online salons, summit seat, resource requests, and member service.', '9800', NULL, 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 10, 0, 'active', '["board","essential","annual"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-board-annual', '100001', '0', 'community', 'board', 811, 'board-annual', 'package-group-board-annual', 'plan-board', 'plan-board-v1', 'sku-board-annual', 'Private Board · Navigator (Annual)', 'One-year Navigator private board membership: fixed peer group, private coaching, company visits and city sessions, curated introductions, and a dedicated member manager.', '29800', NULL, 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 20, 1, 'active', '["board","navigator","annual"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-board-vision-annual', '100001', '0', 'community', 'board', 813, 'board-vision-annual', 'package-group-board-vision-annual', 'plan-board-vision', 'plan-board-vision-v1', 'sku-board-vision-annual', 'Private Board · Vision (Annual)', 'One-year Vision private board membership: exclusive group, senior coaching, team workshop, deep company visits, and deep resource follow-through.', '98000', NULL, 'CNY', 'package', 1, 1, 0, 0, 365, 'once', 30, 0, 'active', '["board","vision","annual"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  category = EXCLUDED.category,
  audience = EXCLUDED.audience,
  external_id = EXCLUDED.external_id,
  package_no = EXCLUDED.package_no,
  package_group_id = EXCLUDED.package_group_id,
  plan_id = EXCLUDED.plan_id,
  plan_version_id = EXCLUDED.plan_version_id,
  sku_id = EXCLUDED.sku_id,
  name = EXCLUDED.name,
  description = EXCLUDED.description,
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

COMMIT;
