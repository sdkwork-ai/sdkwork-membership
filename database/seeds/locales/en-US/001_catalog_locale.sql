-- ============================================================================
-- en-US locale seed: sets display text for membership catalog tables.
--
-- This file runs AFTER common/001_catalog.sql and explicitly sets English
-- display text. It uses UPDATE statements keyed by primary key so re-seeding
-- is idempotent.
--
-- Pricing model: ¥10 = 100 compute credits (1 CNY = 10 credits)
-- point_amount = price × 10
-- ============================================================================

-- ---------------------------------------------------------------------------
-- membership_plan: plan display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_plan SET name = 'Free', description = 'Experience core features with daily bonus compute credits.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-free';
UPDATE membership_plan SET name = 'Basic', description = 'For individual creators, unlock basic AI capabilities.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic';
UPDATE membership_plan SET name = 'Standard', description = 'For professional creators, unlock all AI models.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard';
UPDATE membership_plan SET name = 'Premium', description = 'For teams and power users, enjoy dedicated channels.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium';
UPDATE membership_plan SET name = 'Super', description = 'Ultimate tier with VIP queue, maximum quotas, and exclusive effects.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super';
-- Community (circle) plan family
UPDATE membership_plan SET name = 'Community Basic', description = 'Circle membership: join private circles, unlock exclusive content and member-only events.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-community-basic';

-- ---------------------------------------------------------------------------
-- membership_plan_version: version display titles
-- ---------------------------------------------------------------------------
UPDATE membership_plan_version SET title = 'Free', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-free-v1';
UPDATE membership_plan_version SET title = 'Basic', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1';
UPDATE membership_plan_version SET title = 'Standard', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1';
UPDATE membership_plan_version SET title = 'Premium', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1';
UPDATE membership_plan_version SET title = 'Super', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1';
-- Community (circle) plan family
UPDATE membership_plan_version SET title = 'Community Basic', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-community-basic-v1';

-- ---------------------------------------------------------------------------
-- membership_benefit_definition: benefit display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_benefit_definition SET name = 'Platform free credits', description = 'Daily login free compute credits.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-platform-free-points';
UPDATE membership_benefit_definition SET name = 'Purchased credits', description = 'Compute credits purchased via recharge.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-purchased-points';
UPDATE membership_benefit_definition SET name = 'Subscription monthly credits', description = 'Monthly subscription bonus compute credits.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-daily-points';
UPDATE membership_benefit_definition SET name = 'Seedance 2.0 VIP model', description = 'Access to Seedance 2.0 VIP model.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-seedance-vip-model';
UPDATE membership_benefit_definition SET name = 'Seedance 1.5 Pro model', description = 'Seedance 1.5 Pro model 3% off credits.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-seedance-pro-model';
UPDATE membership_benefit_definition SET name = 'Standard generation lane', description = 'Standard priority generation queue.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-standard-queue';
UPDATE membership_benefit_definition SET name = 'Fast generation lane', description = 'High priority fast generation queue.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-fast-queue';
UPDATE membership_benefit_definition SET name = 'VIP priority lane', description = 'Dedicated VIP queue.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-vip-queue';
UPDATE membership_benefit_definition SET name = 'Video lip sync', description = 'Video lip-sync feature access.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-video-lip-sync';
UPDATE membership_benefit_definition SET name = 'Video HD', description = 'Video HD export feature.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-video-hd';
UPDATE membership_benefit_definition SET name = 'Video frame interpolation', description = 'Video frame interpolation feature.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-video-frame-interp';
UPDATE membership_benefit_definition SET name = 'Image 4.0 limited free', description = 'Image 4.0 free tier resolution.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-image-4k-free';
UPDATE membership_benefit_definition SET name = 'Smart upscale', description = 'Smart upscaling resolution.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-smart-upscale';
UPDATE membership_benefit_definition SET name = 'Watermark-free export', description = 'Export without watermark.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-no-watermark';
UPDATE membership_benefit_definition SET name = 'Generation acceleration', description = 'Accelerated generation speed.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-generation-acceleration';
UPDATE membership_benefit_definition SET name = 'Worry-free refund', description = 'Worry-free refund and priority support.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-vip-support';

-- Privilege benefits (runtime quota)
UPDATE membership_benefit_definition SET name = 'Priority speed-up', description = 'Manual acceleration quota for generation jobs.', updated_at = CURRENT_TIMESTAMP WHERE id = 'seed-benefit-priority-speed-up';
UPDATE membership_benefit_definition SET name = 'Priority queue', description = 'Priority queue capacity for active members.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-definition-priority_queue';
UPDATE membership_benefit_definition SET name = 'AI quota', description = 'Exclusive model and AI quota allowance.', updated_at = CURRENT_TIMESTAMP WHERE id = 'seed-benefit-ai-quota';

-- Community (circle) benefits
UPDATE membership_benefit_definition SET name = 'Private circle access', description = 'Join private circles with member-only entry.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-community-circle-access';
UPDATE membership_benefit_definition SET name = 'Exclusive circle content', description = 'Unlock circle-exclusive posts, resources, and live replays.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-community-exclusive-content';
UPDATE membership_benefit_definition SET name = 'Member-only events', description = 'Priority access to member-only events and meetups.', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-community-member-events';

-- ---------------------------------------------------------------------------
-- membership_plan_benefit: grant_quantity display text (text-type cells only)
-- Numeric cells (e.g. '330', '1', '20') remain unchanged.
-- ---------------------------------------------------------------------------
-- Free plan
UPDATE membership_plan_benefit SET grant_quantity = 'Daily login free credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-free-v1-benefit-platform-points';

-- Basic plan
UPDATE membership_plan_benefit SET grant_quantity = 'Daily login bonus credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '3% off credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = 'Standard generation lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1-benefit-standard-queue';

-- Standard plan
UPDATE membership_plan_benefit SET grant_quantity = 'Daily login bonus credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '3% off credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = 'Standard generation lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1-benefit-standard-queue';

-- Premium plan
UPDATE membership_plan_benefit SET grant_quantity = 'Daily login bonus credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '3% off credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = 'Fast generation lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1-benefit-fast-queue';

-- Super plan
UPDATE membership_plan_benefit SET grant_quantity = 'Daily login bonus credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '3% off credits', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = 'VIP priority lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1-benefit-vip-queue';

-- ---------------------------------------------------------------------------
-- membership_package_group: group display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_package_group SET name = 'Annual subscription', description = '3% off', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-annual';
UPDATE membership_package_group SET name = 'Monthly subscription', description = '1% off', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-monthly';
UPDATE membership_package_group SET name = 'Quarterly subscription', description = '2% off', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-quarterly';
UPDATE membership_package_group SET name = 'Single month purchase', description = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-single';
-- Community (circle) plan family
UPDATE membership_package_group SET name = 'Circle annual membership', description = 'Circle member annual plan', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-community-annual';

-- ---------------------------------------------------------------------------
-- membership_package: package display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_package SET name = 'Community Basic - Annual', description = 'Circle membership annual plan, private community access', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-community-basic-annual';
UPDATE membership_package SET name = 'Basic - Annual', description = 'Annual subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-annual';
UPDATE membership_package SET name = 'Standard - Annual', description = 'Annual subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-annual';
UPDATE membership_package SET name = 'Premium - Annual', description = 'Annual subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-annual';
UPDATE membership_package SET name = 'Basic - Monthly', description = 'Monthly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-monthly';
UPDATE membership_package SET name = 'Standard - Monthly', description = 'Monthly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-monthly';
UPDATE membership_package SET name = 'Premium - Monthly', description = 'Monthly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-monthly';
UPDATE membership_package SET name = 'Basic - Quarterly', description = 'Quarterly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-quarterly';
UPDATE membership_package SET name = 'Standard - Quarterly', description = 'Quarterly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-quarterly';
UPDATE membership_package SET name = 'Premium - Quarterly', description = 'Quarterly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-quarterly';
UPDATE membership_package SET name = 'Basic - Single Month', description = 'One-time purchase, no auto-renew', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-single';
UPDATE membership_package SET name = 'Standard - Single Month', description = 'One-time purchase, no auto-renew', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-single';
UPDATE membership_package SET name = 'Premium - Single Month', description = 'One-time purchase, no auto-renew', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-single';
UPDATE membership_package SET name = 'Super - Annual', description = 'Annual subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-annual';
UPDATE membership_package SET name = 'Super - Monthly', description = 'Monthly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-monthly';
UPDATE membership_package SET name = 'Super - Quarterly', description = 'Quarterly subscription, auto-renew on expiry', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-quarterly';
UPDATE membership_package SET name = 'Super - Single Month', description = 'One-time purchase, no auto-renew', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-single';

-- ---------------------------------------------------------------------------
-- Team (organization) plan family: per-seat subscriptions
-- ---------------------------------------------------------------------------
UPDATE membership_plan SET name = 'Team Starter', description = 'Organization workspace for small teams with pooled compute credits.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-starter';
UPDATE membership_plan SET name = 'Team Growth', description = 'Higher pooled quota, shared agents, and priority lanes for growing teams.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-growth';
UPDATE membership_plan SET name = 'Team Scale', description = 'Maximum pooled quota and dedicated capacity for large organizations.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-scale';

UPDATE membership_plan_version SET title = 'Team Starter', description = 'Organization workspace for small teams with pooled compute credits.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-starter-v1';
UPDATE membership_plan_version SET title = 'Team Growth', description = 'Higher pooled quota, shared agents, and priority lanes for growing teams.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-growth-v1';
UPDATE membership_plan_version SET title = 'Team Scale', description = 'Maximum pooled quota and dedicated capacity for large organizations.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-scale-v1';

UPDATE membership_package_group SET name = 'Team Annual', description = 'Save about 16%', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-annual';
UPDATE membership_package_group SET name = 'Team Monthly', description = 'Cancel anytime', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-monthly';
UPDATE membership_package_group SET name = 'Team Quarterly', description = 'Auto-renews quarterly', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-quarterly';
UPDATE membership_package_group SET name = 'Team Single Month', description = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-single';

UPDATE membership_package SET name = 'Team Starter - Monthly per seat', description = 'Per seat, billed monthly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-monthly';
UPDATE membership_package SET name = 'Team Starter - Annual per seat', description = 'Per seat, billed yearly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-annual';
UPDATE membership_package SET name = 'Team Growth - Monthly per seat', description = 'Per seat, billed monthly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-monthly';
UPDATE membership_package SET name = 'Team Growth - Annual per seat', description = 'Per seat, billed yearly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-annual';
UPDATE membership_package SET name = 'Team Scale - Monthly per seat', description = 'Per seat, billed monthly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-monthly';
UPDATE membership_package SET name = 'Team Scale - Annual per seat', description = 'Per seat, billed yearly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-annual';
UPDATE membership_package SET name = 'Team Starter - Quarterly per seat', description = 'Per seat, billed quarterly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-quarterly';
UPDATE membership_package SET name = 'Team Growth - Quarterly per seat', description = 'Per seat, billed quarterly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-quarterly';
UPDATE membership_package SET name = 'Team Scale - Quarterly per seat', description = 'Per seat, billed quarterly.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-quarterly';
UPDATE membership_package SET name = 'Team Starter - Single month per seat', description = 'Per seat, one month, no auto-renewal.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-single';
UPDATE membership_package SET name = 'Team Growth - Single month per seat', description = 'Per seat, one month, no auto-renewal.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-single';
UPDATE membership_package SET name = 'Team Scale - Single month per seat', description = 'Per seat, one month, no auto-renewal.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-single';

UPDATE membership_plan_benefit SET grant_quantity = 'Shared standard lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-starter-v1-benefit-queue';
UPDATE membership_plan_benefit SET grant_quantity = 'Shared fast lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-growth-v1-benefit-queue';
UPDATE membership_plan_benefit SET grant_quantity = 'Dedicated VIP lane', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-scale-v1-benefit-queue';

-- ---------------------------------------------------------------------------
-- Angel membership (investment qualification) plan family
-- ---------------------------------------------------------------------------
UPDATE membership_plan SET name = 'Angel Standard', description = 'Ordinary angel membership: angel-investor qualification, may exit at Series A (optional, not forced), no next-round co-investment right.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-observer';
UPDATE membership_plan SET name = 'Angel Gold', description = 'Gold angel membership: may exit at Series B (optional, not forced), no next-round co-investment right, company priority repurchase right.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-lead';
UPDATE membership_plan SET name = 'Angel Diamond', description = 'Diamond angel membership: may exit at Series C (optional, not forced), next-round co-investment right and company priority repurchase right.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-partner';

UPDATE membership_plan_version SET title = 'Angel Standard', description = 'May exit at Series A (optional, not forced); no next-round co-investment right.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-observer-v1';
UPDATE membership_plan_version SET title = 'Angel Gold', description = 'May exit at Series B (optional, not forced); company priority repurchase right; no next-round co-investment right.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-lead-v1';
UPDATE membership_plan_version SET title = 'Angel Diamond', description = 'May exit at Series C (optional, not forced); next-round co-investment right and company priority repurchase right.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-partner-v1';

UPDATE membership_qualification_definition SET name = 'Angel investor qualification', description = 'Right to participate as an angel investor in platform-hosted rounds.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_investor_qualification';
UPDATE membership_qualification_definition SET name = 'Next-round co-investment right', description = 'Right to co-invest in the next financing round. Diamond angel members only.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_next_round_co_invest_right';
UPDATE membership_qualification_definition SET name = 'Company priority repurchase right', description = 'The company holds a priority repurchase right over the angel interest. Gold and Diamond angel members.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_company_priority_repurchase';
UPDATE membership_qualification_definition SET name = 'Co-investment right (legacy)', description = 'Historical angel qualification, superseded by the next-round co-investment right.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_co_invest_right';
UPDATE membership_qualification_definition SET name = 'Lead-investment right (legacy)', description = 'Historical angel qualification no longer granted by any tier.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_lead_invest_right';
UPDATE membership_qualification_definition SET name = 'Enterprise workspace administration', description = 'Organization owners can administer members, seats, and billing contacts.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_workspace_admin';
UPDATE membership_qualification_definition SET name = 'Single sign-on (SSO)', description = 'Organization members can sign in through the organization identity provider.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_sso';
UPDATE membership_qualification_definition SET name = 'Enterprise invoicing', description = 'Organization purchases are eligible for consolidated enterprise invoicing.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_invoice';
UPDATE membership_qualification_definition SET name = 'Audit log export', description = 'Organization administrators can export the subscription and seat audit trail.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_audit_log';
UPDATE membership_qualification_definition SET name = 'Dedicated success manager', description = 'A named success manager handles the organization account and escalations.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_dedicated_support';

UPDATE membership_benefit_definition SET name = 'Exit option round', description = 'The financing round at which the holder may exit the angel membership position; exit is an option, not a forced redemption.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'angel_exit_round';
UPDATE membership_benefit_definition SET name = 'Next-round co-investment', description = 'Whether the tier may co-invest in the next financing round.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'angel_next_round_co_invest';
UPDATE membership_benefit_definition SET name = 'Company priority repurchase', description = 'Whether the company holds a priority repurchase right over the angel interest.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'angel_priority_repurchase';

-- Private board memberships (three tiers).
UPDATE membership_benefit_definition SET name = 'Private board community access', description = 'Join the private board community and its verified member network.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_community_access';
UPDATE membership_benefit_definition SET name = 'Private board closed-door sessions', description = 'Private board closed-door sessions and topical salons; the number of sessions depends on the membership tier.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_closed_door';
UPDATE membership_benefit_definition SET name = 'Peer advisory', description = 'Peer advisory with other private board members, delivered according to the membership tier.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_peer_advisory';
UPDATE membership_benefit_definition SET name = 'Resource network', description = 'Resource introductions and member network access; the scope depends on the membership tier.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_resource_network';
UPDATE membership_benefit_definition SET name = 'Dedicated member service', description = 'A named membership manager or advisor for the private board account, with tier-specific service levels.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_dedicated_service';
UPDATE membership_benefit_definition SET name = 'Private board online salons', description = 'Six online closed-door member salons per membership year, with recordings.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_online_salon';
UPDATE membership_benefit_definition SET name = 'Annual summit seats', description = 'Seats to the annual private board summit; transferable inside the member organization with approval.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_summit_seat';
UPDATE membership_benefit_definition SET name = 'Peer advisory board group', description = 'A fixed peer board group of 8 to 12 members meeting six to eight times per membership year; group mode and cadence depend on the tier.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_peer_group';
UPDATE membership_benefit_definition SET name = 'Vision peer board group and private dinners', description = 'A peer board group exclusive to 8 to 10 Vision members, meeting six times per membership year with private dinners.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_executive_group';
UPDATE membership_benefit_definition SET name = 'Company visits and city closed-door sessions', description = 'Company visits and city closed-door sessions for peer learning and in-depth discussion.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_city_salon';
UPDATE membership_benefit_definition SET name = 'Deep company visits', description = 'Two deep company visits per membership year for Vision members.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_deep_visit';
UPDATE membership_benefit_definition SET name = 'One-to-one private board coaching', description = 'One-to-one sessions with a private board coach or specialist; session count and duration depend on the tier.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_private_advisory';
UPDATE membership_benefit_definition SET name = 'Core team strategy workshop', description = 'A one-day strategy workshop for the member core team of 6 to 10 people.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_enterprise_workshop';
UPDATE membership_benefit_definition SET name = 'Resource requests', description = 'Resource requests posted to the private board network.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_resource_requests';
UPDATE membership_benefit_definition SET name = 'Curated introductions', description = 'Curated one-to-one introductions arranged by the membership team.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_resource_matching';
UPDATE membership_benefit_definition SET name = 'Deep resource follow-through', description = 'Extended resource follow-through with at least three follow-ups and a written next step.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_deep_matching';
UPDATE membership_benefit_definition SET name = 'Executive guest seats', description = 'Two observer seats for member executives at designated in-person sessions.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_executive_guest';
UPDATE membership_benefit_definition SET name = 'Member brand feature', description = 'One reviewed member story or insight feature per membership year; reach and conversion are not guaranteed.', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_brand_feature';
UPDATE membership_package_group SET name = 'Angel membership', description = 'One-time angel membership by tier', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-angel-tiers';

UPDATE membership_package SET name = 'Angel Standard', description = 'May exit at Series A (optional, not forced), no next-round co-investment right, no gifted quota.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-angel-standard';
UPDATE membership_package SET name = 'Angel Gold', description = 'May exit at Series B (optional, not forced), company priority repurchase right, 20,000 gifted quota.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-angel-gold';
UPDATE membership_package SET name = 'Angel Diamond', description = 'May exit at Series C (optional, not forced), next-round co-investment right, 100,000 gifted quota.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-angel-diamond';

-- Private board memberships (three tiers)
UPDATE membership_plan SET name = 'Private Board · Essential', description = 'Private Board Essential: an online peer advisory group, six online salons, an annual summit seat, resource requests, and weekday member service.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-essential';
UPDATE membership_plan SET name = 'Private Board · Navigator', description = 'Private Board Navigator: a fixed peer advisory group, two private coaching sessions, four company visits and city closed-door sessions, curated introductions, and a dedicated member manager.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board';
UPDATE membership_plan SET name = 'Private Board · Vision', description = 'Private Board Vision: an exclusive peer advisory group, six private coaching sessions, a core team workshop, deep company visits, and priority resource follow-through.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-vision';
UPDATE membership_plan_version SET title = 'Private Board · Essential', description = 'An online peer advisory group, online salons, summit seat, and resource requests for founders entering the private board network.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-essential-v1';
UPDATE membership_plan_version SET title = 'Private Board · Navigator', description = 'A fixed peer advisory group, private coaching, company visits and city sessions, curated introductions, and a dedicated member manager.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-v1';
UPDATE membership_plan_version SET title = 'Private Board · Vision', description = 'An exclusive peer advisory group, senior coaching, a core team workshop, deep company visits, and deep resource follow-through.', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-vision-v1';
UPDATE membership_qualification_definition SET name = 'Private board member', description = 'Verified private board membership; the holder may join the private board community.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'private_board_member';
UPDATE membership_qualification_definition SET name = 'Private board community access', description = 'Join the private board community. Granted to board members and every angel tier.', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'private_board_community_access';
UPDATE membership_package_group SET name = 'Private Board · Essential (Annual)', description = 'One-year Essential private board membership', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-board-essential-annual';
UPDATE membership_package_group SET name = 'Private Board · Navigator (Annual)', description = 'One-year Navigator private board membership', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-board-annual';
UPDATE membership_package_group SET name = 'Private Board · Vision (Annual)', description = 'One-year Vision private board membership', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-board-vision-annual';
UPDATE membership_package SET name = 'Private Board · Essential (Annual)', description = 'One-year Essential private board membership: online peer advisory group, online salons, summit seat, resource requests, and member service.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-board-essential-annual';
UPDATE membership_package SET name = 'Private Board · Navigator (Annual)', description = 'One-year Navigator private board membership: fixed peer group, private coaching, company visits and city sessions, curated introductions, and a dedicated member manager.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-board-annual';
UPDATE membership_package SET name = 'Private Board · Vision (Annual)', description = 'One-year Vision private board membership: exclusive group, senior coaching, team workshop, deep company visits, and deep resource follow-through.', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-board-vision-annual';

-- English display values for tier benefits
UPDATE membership_plan_benefit AS pb
SET grant_quantity = v.grant_quantity, updated_at = CURRENT_TIMESTAMP
FROM (VALUES
  ('plan-board-essential-v1-benefit-online-salon', '6 sessions/year'),
  ('plan-board-essential-v1-benefit-peer-group', '8–10 members, 6 sessions/year (online)'),
  ('plan-board-essential-v1-benefit-summit-seat', '1 seat/year'),
  ('plan-board-essential-v1-benefit-resource-requests', '4 requests/year'),
  ('plan-board-essential-v1-benefit-dedicated-service', 'Weekday response within 24h'),
  ('plan-board-v1-benefit-online-salon', '6 sessions/year'),
  ('plan-board-v1-benefit-summit-seat', '2 seats/year'),
  ('plan-board-v1-benefit-peer-group', '10–12 members, 8 sessions/year'),
  ('plan-board-v1-benefit-city-salon', '4 sessions/year'),
  ('plan-board-v1-benefit-private-advisory', '2 sessions/year (2h each)'),
  ('plan-board-v1-benefit-resource-requests', 'Unlimited'),
  ('plan-board-v1-benefit-resource-matching', '2 matches/year'),
  ('plan-board-v1-benefit-dedicated-service', 'Dedicated member manager, 4h response'),
  ('plan-board-vision-v1-benefit-online-salon', '6 sessions/year'),
  ('plan-board-vision-v1-benefit-summit-seat', '4 seats/year'),
  ('plan-board-vision-v1-benefit-executive-group', '8–10 members, 6 sessions/year'),
  ('plan-board-vision-v1-benefit-city-salon', '6 sessions/year'),
  ('plan-board-vision-v1-benefit-deep-visit', '2 visits/year'),
  ('plan-board-vision-v1-benefit-private-advisory', '6 sessions/year (4 senior + 2 specialist)'),
  ('plan-board-vision-v1-benefit-enterprise-workshop', '1 workshop/year (1 day, 6–10 people)'),
  ('plan-board-vision-v1-benefit-resource-requests', 'Unlimited'),
  ('plan-board-vision-v1-benefit-resource-matching', '6 matches/year'),
  ('plan-board-vision-v1-benefit-deep-matching', '2 deep follow-throughs/year'),
  ('plan-board-vision-v1-benefit-executive-guest', '2 seats (2 designated sessions each)'),
  ('plan-board-vision-v1-benefit-dedicated-service', 'Senior advisor/manager, 2h response')
) AS v(id, grant_quantity)
WHERE pb.id = v.id;
