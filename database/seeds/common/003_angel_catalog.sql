-- Angel membership (investment qualification) and enterprise qualification seed
-- for tenant 100001.
--
-- Angel membership is a distinct audience from personal and team:
--   * `audience = 'angel'` and `category = 'investment'`
--   * buying a package grants an angel-investor qualification and the tier's
--     exit/co-investment/repurchase rights instead of a compute membership
--   * the three tiers are the product: Standard may exit at Series A, Gold may
--     exit at Series B with the company priority repurchase right, Diamond may
--     exit at Series C with the next-round co-investment right. The exit round
--     is an option for the holder, not a forced redemption. Only Diamond may
--     co-invest; Standard and Gold explicitly carry no next-round right.
--   * angel membership is a one-time purchase, not a renewal: there is no
--     annual/single-payment split and every package uses `recurrence_cycle =
--     'once'`.
--   * `gift_quota_amount` is the optional gifted platform quota (Gold 20,000,
--     Diamond 100,000) and defaults to 0 for Standard.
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
  ('qualification-definition-angel-next-round-co-invest-right', NULL, '100001', '0', 'angel_next_round_co_invest_right', 'Next-round co-investment right', 'investor', 'Allows the holder to co-invest in the next financing round of the platform-hosted project. Diamond angel members only.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-angel-company-priority-repurchase', NULL, '100001', '0', 'angel_company_priority_repurchase', 'Company priority repurchase right', 'investor', 'The company holds a priority repurchase right over the holder''s angel interest at the agreed exit round. Gold and Diamond angel members.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-private-board-member', NULL, '100001', '0', 'private_board_member', 'Private board member', 'membership', 'Private board membership: the holder is a verified member of the private board community.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('qualification-definition-private-board-community-access', NULL, '100001', '0', 'private_board_community_access', 'Private board community access', 'service', 'Allows the holder to join the private board community. Granted to board members and every angel tier.', 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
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
-- 2. Angel plans: Standard / Gold / Diamond.
-- ---------------------------------------------------------------------------
INSERT INTO membership_plan (
  id, tenant_id, organization_id, category, audience, plan_no, plan_code, name, rank,
  gift_quota_amount, max_members, description, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-angel-observer', '100001', '0', 'investment', 'angel', 'angel-standard', 'angel_standard', 'Angel Standard', 10, 0, 100, 'Ordinary angel membership: angel-investor qualification, may exit at Series A, no next-round co-investment right.', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead', '100001', '0', 'investment', 'angel', 'angel-gold', 'angel_gold', 'Angel Gold', 11, 20000, 50, 'Gold angel membership: may exit at Series B, no next-round co-investment right, company priority repurchase right included.', 21, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner', '100001', '0', 'investment', 'angel', 'angel-diamond', 'angel_diamond', 'Angel Diamond', 12, 100000, 20, 'Diamond angel membership: may exit at Series C, next-round co-investment right and company priority repurchase right included.', 22, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
  ('plan-angel-observer-v1', '100001', '0', 'plan-angel-observer', 'v1', 'Angel Standard', 'Ordinary angel membership: may exit at Series A (optional, not forced), no next-round co-investment right.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1', '100001', '0', 'plan-angel-lead', 'v1', 'Angel Gold', 'Gold angel membership: may exit at Series B (optional, not forced), company priority repurchase right, no next-round co-investment right.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1', '100001', '0', 'plan-angel-partner', 'v1', 'Angel Diamond', 'Diamond angel membership: may exit at Series C (optional, not forced), next-round co-investment right and company priority repurchase right.', 'published', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  title = EXCLUDED.title,
  description = EXCLUDED.description,
  lifecycle_status = EXCLUDED.lifecycle_status,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 3. Angel rights: exit round, next-round co-investment, repurchase.
--
-- The benefit rows carry display terms (exit round letter / included) that the
-- purchase surface renders next to the tier; the qualification rows carry the
-- enforced capabilities granted on fulfillment.
-- ---------------------------------------------------------------------------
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

-- Replace the tier bindings so a reseed converges on the current matrix.
DELETE FROM membership_plan_qualification
WHERE plan_id IN ('plan-angel-observer', 'plan-angel-lead', 'plan-angel-partner');

DELETE FROM membership_plan_benefit
WHERE plan_id IN ('plan-angel-observer', 'plan-angel-lead', 'plan-angel-partner');

INSERT INTO membership_plan_qualification (
  id, tenant_id, organization_id, plan_id, plan_version_id, qualification_id,
  qualification_code, sort_weight, status, created_at, updated_at
) VALUES
  ('plan-angel-observer-v1-qualification-1', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-qualification-1', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-qualification-2', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-angel-company-priority-repurchase', 'angel_company_priority_repurchase', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-1', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-investor-qualification', 'angel_investor_qualification', 1, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-2', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-next-round-co-invest-right', 'angel_next_round_co_invest_right', 2, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-3', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-angel-company-priority-repurchase', 'angel_company_priority_repurchase', 3, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-observer-v1-qualification-board-community', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-qualification-board-community', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-qualification-board-community', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'qualification-definition-private-board-community-access', 'private_board_community_access', 4, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
  ('plan-angel-observer-v1-benefit-exit-round', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-angel-exit-round', 'angel_exit_round', 'A', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-observer-v1-benefit-next-round-co-invest', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-angel-next-round-co-invest', 'angel_next_round_co_invest', 'none', NULL, 'not_included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-observer-v1-benefit-priority-repurchase', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-angel-priority-repurchase', 'angel_priority_repurchase', 'none', NULL, 'not_included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-benefit-exit-round', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-angel-exit-round', 'angel_exit_round', 'B', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-benefit-next-round-co-invest', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-angel-next-round-co-invest', 'angel_next_round_co_invest', 'none', NULL, 'not_included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-benefit-priority-repurchase', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-angel-priority-repurchase', 'angel_priority_repurchase', 'included', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-benefit-exit-round', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-angel-exit-round', 'angel_exit_round', 'C', NULL, 'included', 10, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-benefit-next-round-co-invest', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-angel-next-round-co-invest', 'angel_next_round_co_invest', 'included', NULL, 'included', 11, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-benefit-priority-repurchase', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-angel-priority-repurchase', 'angel_priority_repurchase', 'included', NULL, 'included', 12, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-observer-v1-benefit-board-community', '100001', '0', 'plan-angel-observer', 'plan-angel-observer-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-lead-v1-benefit-board-community', '100001', '0', 'plan-angel-lead', 'plan-angel-lead-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('plan-angel-partner-v1-benefit-board-community', '100001', '0', 'plan-angel-partner', 'plan-angel-partner-v1', 'benefit-definition-private-board-community-access', 'private_board_community_access', 'included', NULL, 'included', 13, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (id) DO UPDATE SET
  benefit_id = EXCLUDED.benefit_id,
  benefit_code = EXCLUDED.benefit_code,
  grant_quantity = EXCLUDED.grant_quantity,
  grant_period = EXCLUDED.grant_period,
  usage_policy = EXCLUDED.usage_policy,
  sort_weight = EXCLUDED.sort_weight,
  status = EXCLUDED.status,
  updated_at = EXCLUDED.updated_at;

-- ---------------------------------------------------------------------------
-- 4. One angel catalog group with one one-time package per tier.
--
-- The annual/single-payment split is retired: angel membership is a one-time
-- purchase whose term ends at the tier's exit round.
-- ---------------------------------------------------------------------------
INSERT INTO membership_package_group (
  id, tenant_id, organization_id, category, audience, external_id, group_no, name,
  description, billing_cycle, duration_days, display_channel, sort_weight, status,
  created_at, updated_at
) VALUES
  ('package-group-angel-tiers', '100001', '0', 'investment', 'angel', 703, 'angel-tiers', 'Angel membership', 'One-time angel membership by tier', 'once', 1825, 'all', 20, 'active', CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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
  ('package-angel-standard', '100001', '0', 'investment', 'angel', 717, 'angel-standard', 'package-group-angel-tiers', 'plan-angel-observer', 'plan-angel-observer-v1', 'sku-angel-standard',
   'Angel Standard', 'Ordinary angel membership: may exit at Series A, no next-round co-investment right, no gifted quota.', '12800', '12800', 'CNY', 'package', 1, 1, 0, 0, 1095, 'once', 10, 0, 'active', '["angel","standard","exit-a"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-gold', '100001', '0', 'investment', 'angel', 718, 'angel-gold', 'package-group-angel-tiers', 'plan-angel-lead', 'plan-angel-lead-v1', 'sku-angel-gold',
   'Angel Gold', 'Gold angel membership: may exit at Series B, company priority repurchase right, 20,000 gifted quota.', '49800', '49800', 'CNY', 'package', 1, 1, 0, 0, 1460, 'once', 11, 1, 'active', '["angel","gold","exit-b","repurchase","recommended"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP),
  ('package-angel-diamond', '100001', '0', 'investment', 'angel', 719, 'angel-diamond', 'package-group-angel-tiers', 'plan-angel-partner', 'plan-angel-partner-v1', 'sku-angel-diamond',
   'Angel Diamond', 'Diamond angel membership: may exit at Series C, next-round co-investment right, 100,000 gifted quota.', '238000', '238000', 'CNY', 'package', 1, 1, 0, 0, 1825, 'once', 12, 0, 'active', '["angel","diamond","exit-c","co-invest"]'::jsonb, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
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

INSERT INTO membership_catalog_program (
  id, tenant_id, organization_id, audience, enabled, version, created_at, updated_at
) VALUES
  ('membership-catalog-program-board-100001', '100001', '0', 'board', TRUE, 0, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)
ON CONFLICT (tenant_id, organization_id, audience) DO NOTHING;

-- ---------------------------------------------------------------------------
-- 6. Enterprise benefit + qualification completion.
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
