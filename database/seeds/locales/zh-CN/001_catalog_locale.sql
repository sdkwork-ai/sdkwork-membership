-- ============================================================================
-- zh-CN locale seed: overrides display text for membership catalog tables.
--
-- This file runs AFTER common/001_catalog.sql and overwrites English default
-- display fields with Simplified Chinese text. It uses UPDATE statements keyed
-- by primary key so re-seeding is idempotent.
--
-- Pricing model: 10元 = 100算力积分 (1元 = 10算力积分)
-- point_amount = price × 10
-- ============================================================================

-- ---------------------------------------------------------------------------
-- membership_plan: plan display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_plan SET name = '免费版', description = '体验核心功能，每日赠送算力积分。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-free';
UPDATE membership_plan SET name = '基础版', description = '面向个人创作者，解锁基础AI能力。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic';
UPDATE membership_plan SET name = '标准版', description = '面向专业创作者，解锁全部AI模型。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard';
UPDATE membership_plan SET name = '巅峰版', description = '面向团队和重度用户，享受专属通道。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium';
UPDATE membership_plan SET name = '超级版', description = '顶级VIP通道、最大配额与专属特效。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super';
-- Community (circle) plan family
UPDATE membership_plan SET name = '圈子基础会员', description = '圈子会员：加入私密圈子，解锁专属内容与会员活动。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-community-basic';

-- ---------------------------------------------------------------------------
-- membership_plan_version: version display titles
-- ---------------------------------------------------------------------------
UPDATE membership_plan_version SET title = '免费版', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-free-v1';
UPDATE membership_plan_version SET title = '基础版', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1';
UPDATE membership_plan_version SET title = '标准版', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1';
UPDATE membership_plan_version SET title = '巅峰版', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1';
UPDATE membership_plan_version SET title = '超级版', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1';
-- Community (circle) plan family
UPDATE membership_plan_version SET title = '圈子基础会员', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-community-basic-v1';

-- ---------------------------------------------------------------------------
-- membership_benefit_definition: benefit display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_benefit_definition SET name = '平台免费算力积分', description = '每日登录免费算力积分。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-platform-free-points';
UPDATE membership_benefit_definition SET name = '充值购买算力积分', description = '充值购买的算力积分。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-purchased-points';
UPDATE membership_benefit_definition SET name = '订阅会员算力积分', description = '每月订阅赠送算力积分。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-daily-points';
UPDATE membership_benefit_definition SET name = 'Seedance 2.0 VIP模型', description = 'Seedance 2.0 VIP模型使用权限。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-seedance-vip-model';
UPDATE membership_benefit_definition SET name = 'Seedance 1.5 Pro模型', description = 'Seedance 1.5 Pro模型算力积分折扣。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-seedance-pro-model';
UPDATE membership_benefit_definition SET name = '标准生成通道', description = '标准优先级生成通道。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-standard-queue';
UPDATE membership_benefit_definition SET name = '快速生成通道', description = '高优先级快速生成通道。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-fast-queue';
UPDATE membership_benefit_definition SET name = 'VIP优先通道', description = '专属VIP生成通道。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-vip-queue';
UPDATE membership_benefit_definition SET name = '视频对口型', description = '视频对口型功能权限。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-video-lip-sync';
UPDATE membership_benefit_definition SET name = '视频高清', description = '视频高清导出功能。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-video-hd';
UPDATE membership_benefit_definition SET name = '视频补帧', description = '视频补帧功能。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-video-frame-interp';
UPDATE membership_benefit_definition SET name = '图片4.0限时免费', description = '图片4.0免费分辨率。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-image-4k-free';
UPDATE membership_benefit_definition SET name = '智能超清', description = '智能超清分辨率。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-smart-upscale';
UPDATE membership_benefit_definition SET name = '去除品牌水印', description = '导出无水印。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-no-watermark';
UPDATE membership_benefit_definition SET name = '生成加速', description = '加速生成速度。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-generation-acceleration';
UPDATE membership_benefit_definition SET name = '无忧退款', description = '无忧退款及优先客服支持。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-vip-support';

-- Privilege benefits (runtime quota)
UPDATE membership_benefit_definition SET name = '加速加速', description = '生成任务手动加速配额。', updated_at = CURRENT_TIMESTAMP WHERE id = 'seed-benefit-priority-speed-up';
UPDATE membership_benefit_definition SET name = '优先队列', description = '活跃会员优先队列容量。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-definition-priority_queue';
UPDATE membership_benefit_definition SET name = 'AI配额', description = '专属模型和AI配额。', updated_at = CURRENT_TIMESTAMP WHERE id = 'seed-benefit-ai-quota';

-- Community (circle) benefits
UPDATE membership_benefit_definition SET name = '私密圈子入口', description = '加入私密圈子，会员专属入口。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-community-circle-access';
UPDATE membership_benefit_definition SET name = '圈子专属内容', description = '解锁圈子专属帖子、资源与直播回放。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-community-exclusive-content';
UPDATE membership_benefit_definition SET name = '会员专属活动', description = '会员专属活动与线下聚会优先参与。', updated_at = CURRENT_TIMESTAMP WHERE id = 'benefit-community-member-events';

-- ---------------------------------------------------------------------------
-- membership_plan_benefit: grant_quantity display text (text-type cells only)
-- Numeric cells (e.g. '330', '1', '20') remain unchanged.
-- ---------------------------------------------------------------------------
-- Free plan
UPDATE membership_plan_benefit SET grant_quantity = '每日登录免费算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-free-v1-benefit-platform-points';

-- Basic plan
UPDATE membership_plan_benefit SET grant_quantity = '每日登录赠送算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '9.7折算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = '标准生成通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-basic-v1-benefit-standard-queue';

-- Standard plan
UPDATE membership_plan_benefit SET grant_quantity = '每日登录赠送算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '9.7折算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = '标准生成通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-standard-v1-benefit-standard-queue';

-- Premium plan
UPDATE membership_plan_benefit SET grant_quantity = '每日登录赠送算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '9.7折算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = '快速生成通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-premium-v1-benefit-fast-queue';

-- Super plan
UPDATE membership_plan_benefit SET grant_quantity = '每日登录赠送算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1-benefit-platform-points';
UPDATE membership_plan_benefit SET grant_quantity = '9.7折算力积分', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1-benefit-seedance-pro';
UPDATE membership_plan_benefit SET grant_quantity = 'VIP专属通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-super-v1-benefit-vip-queue';

-- ---------------------------------------------------------------------------
-- membership_package_group: group display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_package_group SET name = '连续包年', description = '9.7折', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-annual';
UPDATE membership_package_group SET name = '连续包月', description = '9.9折', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-monthly';
UPDATE membership_package_group SET name = '连续包季', description = '9.8折', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-quarterly';
UPDATE membership_package_group SET name = '单月购买', description = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-single';
-- Community (circle) plan family
UPDATE membership_package_group SET name = '圈子年度会员', description = '圈子会员年度方案', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-community-annual';

-- ---------------------------------------------------------------------------
-- membership_package: package display names and descriptions
-- ---------------------------------------------------------------------------
UPDATE membership_package SET name = '圈子基础会员 - 年度', description = '圈子会员年度方案，私密圈子访问', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-community-basic-annual';
UPDATE membership_package SET name = '基础版 - 连续包年', description = '连续包年订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-annual';
UPDATE membership_package SET name = '标准版 - 连续包年', description = '连续包年订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-annual';
UPDATE membership_package SET name = '巅峰版 - 连续包年', description = '连续包年订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-annual';
UPDATE membership_package SET name = '基础版 - 连续包月', description = '连续包月订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-monthly';
UPDATE membership_package SET name = '标准版 - 连续包月', description = '连续包月订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-monthly';
UPDATE membership_package SET name = '巅峰版 - 连续包月', description = '连续包月订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-monthly';
UPDATE membership_package SET name = '基础版 - 连续包季', description = '连续包季订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-quarterly';
UPDATE membership_package SET name = '标准版 - 连续包季', description = '连续包季订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-quarterly';
UPDATE membership_package SET name = '巅峰版 - 连续包季', description = '连续包季订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-quarterly';
UPDATE membership_package SET name = '基础版 - 单月购买', description = '一次性购买，不自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-basic-single';
UPDATE membership_package SET name = '标准版 - 单月购买', description = '一次性购买，不自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-standard-single';
UPDATE membership_package SET name = '巅峰版 - 单月购买', description = '一次性购买，不自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-premium-single';
UPDATE membership_package SET name = '超级版 - 连续包年', description = '连续包年订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-annual';
UPDATE membership_package SET name = '超级版 - 连续包月', description = '连续包月订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-monthly';
UPDATE membership_package SET name = '超级版 - 连续包季', description = '连续包季订阅，到期自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-quarterly';
UPDATE membership_package SET name = '超级版 - 单月购买', description = '一次性购买，不自动续费', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-super-single';

-- ---------------------------------------------------------------------------
-- Team (organization) plan family: per-seat subscriptions
-- ---------------------------------------------------------------------------
UPDATE membership_plan SET name = '团队基础版', description = '面向小型团队的组织空间，算力额度按席位共享。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-starter';
UPDATE membership_plan SET name = '团队专业版', description = '更高共享额度、团队级智能体与快速通道，适合成长中的团队。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-growth';
UPDATE membership_plan SET name = '团队旗舰版', description = '最高共享额度与专属通道，面向大型组织。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-scale';

UPDATE membership_plan_version SET title = '团队基础版', description = '面向小型团队的组织空间，算力额度按席位共享。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-starter-v1';
UPDATE membership_plan_version SET title = '团队专业版', description = '更高共享额度、团队级智能体与快速通道，适合成长中的团队。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-growth-v1';
UPDATE membership_plan_version SET title = '团队旗舰版', description = '最高共享额度与专属通道，面向大型组织。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-scale-v1';

-- Team groups mirror the personal four-option wording because the team plan cards
-- render one cycle tab per group as `group.name + group.description`
-- (连续包年 9.7折 / 连续包月 9.9折 / 连续包季 9.8折 / 单月购买).
UPDATE membership_package_group SET name = '连续包年', description = '9.7折', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-annual';
UPDATE membership_package_group SET name = '连续包月', description = '9.9折', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-monthly';
UPDATE membership_package_group SET name = '连续包季', description = '9.8折', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-quarterly';
UPDATE membership_package_group SET name = '单月购买', description = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-team-single';

UPDATE membership_package SET name = '团队基础版 - 按月按席位', description = '按席位计费，每月结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-monthly';
UPDATE membership_package SET name = '团队基础版 - 按年按席位', description = '按席位计费，每年结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-annual';
UPDATE membership_package SET name = '团队专业版 - 按月按席位', description = '按席位计费，每月结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-monthly';
UPDATE membership_package SET name = '团队专业版 - 按年按席位', description = '按席位计费，每年结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-annual';
UPDATE membership_package SET name = '团队旗舰版 - 按月按席位', description = '按席位计费，每月结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-monthly';
UPDATE membership_package SET name = '团队旗舰版 - 按年按席位', description = '按席位计费，每年结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-annual';
UPDATE membership_package SET name = '团队基础版 - 按季按席位', description = '按席位计费，每季度结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-quarterly';
UPDATE membership_package SET name = '团队专业版 - 按季按席位', description = '按席位计费，每季度结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-quarterly';
UPDATE membership_package SET name = '团队旗舰版 - 按季按席位', description = '按席位计费，每季度结算。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-quarterly';
UPDATE membership_package SET name = '团队基础版 - 按单月按席位', description = '按席位计费，单月购买，不自动续费。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-starter-single';
UPDATE membership_package SET name = '团队专业版 - 按单月按席位', description = '按席位计费，单月购买，不自动续费。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-growth-single';
UPDATE membership_package SET name = '团队旗舰版 - 按单月按席位', description = '按席位计费，单月购买，不自动续费。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-team-scale-single';

UPDATE membership_plan_benefit SET grant_quantity = '共享标准通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-starter-v1-benefit-queue';
UPDATE membership_plan_benefit SET grant_quantity = '共享快速通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-growth-v1-benefit-queue';
UPDATE membership_plan_benefit SET grant_quantity = '专属 VIP 通道', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-team-scale-v1-benefit-queue';

-- ---------------------------------------------------------------------------
-- Angel membership (investment qualification) plan family
-- ---------------------------------------------------------------------------
UPDATE membership_plan SET name = '普通天使会员', description = '普通天使会员：获得天使投资人出资资格，可在 A 轮退出（非强制），无下一轮跟投资格。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-observer';
UPDATE membership_plan SET name = '黄金天使会员', description = '黄金天使会员：可在 B 轮退出（非强制），无下一轮跟投资格，公司享有优先回购权。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-lead';
UPDATE membership_plan SET name = '钻石天使会员', description = '钻石天使会员：可在 C 轮退出（非强制），享有下一轮跟投资格与公司优先回购权。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-partner';

UPDATE membership_plan_version SET title = '普通天使会员', description = '可在 A 轮退出（非强制），无下一轮跟投资格。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-observer-v1';
UPDATE membership_plan_version SET title = '黄金天使会员', description = '可在 B 轮退出（非强制），无下一轮跟投资格，公司优先回购权。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-lead-v1';
UPDATE membership_plan_version SET title = '钻石天使会员', description = '可在 C 轮退出（非强制），下一轮跟投资格与公司优先回购权。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-angel-partner-v1';

UPDATE membership_qualification_definition SET name = '天使投资人资格', description = '获得参与平台路演项目天使轮出资的资格。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_investor_qualification';
UPDATE membership_qualification_definition SET name = '下一轮跟投资格', description = '可在下一轮融资中跟投平台项目，仅钻石天使会员享有。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_next_round_co_invest_right';
UPDATE membership_qualification_definition SET name = '公司优先回购权', description = '公司对持有人的天使权益享有优先回购权，黄金与钻石天使会员享有。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_company_priority_repurchase';
UPDATE membership_qualification_definition SET name = '跟投资格（历史）', description = '历史天使会员资格，已由下一轮跟投资格取代。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_co_invest_right';
UPDATE membership_qualification_definition SET name = '领投资格（历史）', description = '历史天使会员资格，当前等级不再授予。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'angel_lead_invest_right';
UPDATE membership_qualification_definition SET name = '企业工作台管理资格', description = '组织所有者可管理成员、席位与账单联系人。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_workspace_admin';
UPDATE membership_qualification_definition SET name = '企业单点登录', description = '组织成员可通过企业身份提供商登录。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_sso';
UPDATE membership_qualification_definition SET name = '企业发票资格', description = '组织采购支持合并开具企业发票。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_invoice';
UPDATE membership_qualification_definition SET name = '审计日志导出', description = '组织管理员可导出订阅与席位审计记录。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_audit_log';
UPDATE membership_qualification_definition SET name = '专属客户成功经理', description = '为组织账户配备专属客户成功经理与升级通道。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'enterprise_dedicated_support';

UPDATE membership_benefit_definition SET name = '可退出轮次', description = '持有人可选择退出的融资轮次；退出是权利，不是强制赎回。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'angel_exit_round';
UPDATE membership_benefit_definition SET name = '下一轮跟投资格', description = '是否可在下一轮融资中跟投。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'angel_next_round_co_invest';
UPDATE membership_benefit_definition SET name = '公司优先回购权', description = '公司是否对天使权益享有优先回购权。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'angel_priority_repurchase';

-- Private board memberships (three tiers).
UPDATE membership_benefit_definition SET name = '可加入私董会社群', description = '可加入经实名认证的私董会社群与会员网络。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_community_access';
UPDATE membership_benefit_definition SET name = '私董会闭门活动', description = '私董会闭门沙龙与专题活动；具体场次以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_closed_door';
UPDATE membership_benefit_definition SET name = '同侪私董顾问', description = '与私董会成员的同侪顾问交流；具体频率与小组形式以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_peer_advisory';
UPDATE membership_benefit_definition SET name = '资源对接网络', description = '私董会网络内的资源推荐与对接；具体范围以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_resource_network';
UPDATE membership_benefit_definition SET name = '专属会员服务', description = '为私董会会员配备专属会员经理或顾问；具体响应标准以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_dedicated_service';
UPDATE membership_benefit_definition SET name = '线上闭门沙龙', description = '每个会员年度 6 场线上闭门沙龙，可观看回放。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_online_salon';
UPDATE membership_benefit_definition SET name = '年度峰会席位', description = '年度私董会峰会门票；可在本企业内报备转让。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_summit_seat';
UPDATE membership_benefit_definition SET name = '同侪私董小组', description = '8–12 位成员组成的固定同侪私董小组，按档位参加线上或线下闭门会议，全年 6–8 次。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_peer_group';
UPDATE membership_benefit_definition SET name = '远见私董小组/私享晚宴', description = '8–10 位远见会员的专属同侪私董小组，全年 6 次，含私享闭门晚宴。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_executive_group';
UPDATE membership_benefit_definition SET name = '企业互访/城市闭门活动', description = '企业互访与城市闭门活动，用于同侪学习和深度讨论。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_city_salon';
UPDATE membership_benefit_definition SET name = '深度企业参访', description = '远见会员专属的年度 2 次深度企业参访。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_deep_visit';
UPDATE membership_benefit_definition SET name = '1 对 1 私董教练', description = '与私董教练或专项专家进行 1 对 1 会谈，次数与时长以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_private_advisory';
UPDATE membership_benefit_definition SET name = '核心团队战略工作坊', description = '面向会员核心团队（6–10 人）的 1 天战略工作坊。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_enterprise_workshop';
UPDATE membership_benefit_definition SET name = '资源需求发布', description = '在私董会网络内发布资源需求，次数以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_resource_requests';
UPDATE membership_benefit_definition SET name = '定向资源撮合', description = '由会员服务团队筛选并安排的定向引荐，次数以所购档位为准。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_resource_matching';
UPDATE membership_benefit_definition SET name = '深度资源推进', description = '对重点资源需求进行多次跟进，并形成书面下一步计划。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_deep_matching';
UPDATE membership_benefit_definition SET name = '高管观察席', description = '会员可指定本企业高管参加指定线下活动的观察席位。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_executive_guest';
UPDATE membership_benefit_definition SET name = '品牌内容机会', description = '平台审核后发布 1 次会员观点或案例；不承诺阅读量或商业转化。', updated_at = CURRENT_TIMESTAMP WHERE benefit_code = 'private_board_brand_feature';
UPDATE membership_package_group SET name = '天使会员', description = '按等级一次性购买，至对应轮次退出', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-angel-tiers';

UPDATE membership_package SET name = '普通天使会员', description = '可在 A 轮退出（非强制），无下一轮跟投资格，不赠送额度。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-angel-standard';
UPDATE membership_package SET name = '黄金天使会员', description = '可在 B 轮退出（非强制），公司优先回购权，赠送 20,000 平台额度。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-angel-gold';
UPDATE membership_package SET name = '钻石天使会员', description = '可在 C 轮退出（非强制），下一轮跟投资格，赠送 100,000 平台额度。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-angel-diamond';

-- Private board memberships (three tiers)
UPDATE membership_plan SET name = '私董会·启航会员', description = '私董会·启航会员：线上同侪私董小组、全年 6 场线上闭门沙龙、年度峰会 1 席、资源需求发布与工作日会员服务。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-essential';
UPDATE membership_plan SET name = '私董会·领航会员', description = '私董会·领航会员：固定同侪私董小组、2 次 1 对 1 私董教练、4 次企业互访/城市闭门活动、定向资源撮合与专属会员经理。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board';
UPDATE membership_plan SET name = '私董会·远见会员', description = '私董会·远见会员：远见私董小组、6 次 1 对 1 私董教练、核心团队战略工作坊、深度企业参访与深度资源推进。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-vision';
UPDATE membership_plan_version SET title = '私董会·启航会员', description = '线上同侪私董小组、线上闭门沙龙、年度峰会席位与资源需求发布，适合初入私董会网络的创始人。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-essential-v1';
UPDATE membership_plan_version SET title = '私董会·领航会员', description = '固定同侪私董小组、1 对 1 私董教练、企业互访/城市闭门活动、定向资源撮合与专属会员经理。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-v1';
UPDATE membership_plan_version SET title = '私董会·远见会员', description = '远见私董小组、资深私董教练 1 对 1、核心团队工作坊、深度企业参访与深度资源推进。', updated_at = CURRENT_TIMESTAMP WHERE id = 'plan-board-vision-v1';
UPDATE membership_qualification_definition SET name = '私董会会员资格', description = '经审核的私董会会员身份，可加入私董会社群。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'private_board_member';
UPDATE membership_qualification_definition SET name = '私董会社群准入', description = '可加入私董会社群；私董会会员与全部天使会员自动获得。', updated_at = CURRENT_TIMESTAMP WHERE qualification_code = 'private_board_community_access';
UPDATE membership_package_group SET name = '私董会·启航会员（一年期）', description = '一年期启航会员：线上同侪私董小组、共学与基础资源链接', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-board-essential-annual';
UPDATE membership_package_group SET name = '私董会·领航会员（一年期）', description = '一年期领航会员：固定同侪私董小组、1 对 1 私董教练与企业互访', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-board-annual';
UPDATE membership_package_group SET name = '私董会·远见会员（一年期）', description = '一年期远见会员：远见私董小组、企业工作坊与深度资源推进', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-group-board-vision-annual';
UPDATE membership_package SET name = '私董会·启航会员（一年期）', description = '一年期启航会员：线上同侪私董小组、6 场线上闭门沙龙、年度峰会 1 席、资源需求发布与会员服务。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-board-essential-annual';
UPDATE membership_package SET name = '私董会·领航会员（一年期）', description = '一年期领航会员：固定同侪私董小组、2 次 1 对 1 私董教练、4 次企业互访/城市闭门活动、定向资源撮合与专属会员经理。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-board-annual';
UPDATE membership_package SET name = '私董会·远见会员（一年期）', description = '一年期远见会员：远见私董小组、6 次 1 对 1 私董教练、核心团队战略工作坊、深度企业参访与深度资源推进。', updated_at = CURRENT_TIMESTAMP WHERE id = 'package-board-vision-annual';
