import {
  formatSdkworkMembershipCurrencyCny,
  formatSdkworkMembershipPoints,
  toNullableSdkworkMembershipNumber,
  toSdkworkMembershipNumber,
  toSdkworkMembershipOptionalString,
} from "@sdkwork/membership-service";
import { formatMoney } from "@sdkwork/utils/money";
import { SDKWORK_SUBSCRIPTION_CATALOG_UNAVAILABLE_TIER_KEY } from "./subscription-catalog-content";
import type {
  SdkworkSubscriptionCatalogBillingCycleOption,
  SdkworkSubscriptionCatalogComparisonCategory,
  SdkworkSubscriptionCatalogComparisonCell,
  SdkworkSubscriptionCatalogPlanCardModel,
  SdkworkSubscriptionCatalogPlanFeature,
} from "./subscription-catalog-content";

export interface RemoteMembershipCatalogPackage {
  description?: string;
  durationDays?: number | string;
  id?: number | string;
  levelName?: string;
  name?: string;
  originalPrice?: number | string;
  planName?: string;
  pointAmount?: number | string;
  price?: number | string;
  recommended?: boolean;
  sortWeight?: number | string;
  tags?: string[];
}

export interface RemoteMembershipCatalogPackageGroup {
  description?: string;
  id?: number | string;
  name?: string;
  packages?: RemoteMembershipCatalogPackage[];
  sortWeight?: number | string;
}

export interface RemoteMembershipCatalogPlan {
  id?: number | string;
  name?: string;
  rank?: number | string;
}

export interface RemoteMembershipCatalogBenefit {
  benefitKey?: string;
  description?: string;
  displayValue?: string;
  id?: number | string;
  name?: string;
  type?: string;
  usageLimit?: number | string;
}

export interface SdkworkSubscriptionCatalogTierColumnModel {
  buttonDisabled?: boolean;
  buttonText: string;
  isCurrentPlan?: boolean;
  membershipTierKey: string;
  name: string;
  packageId: string;
  packageNumericId: number;
  packagePeriodLabel: string;
  priceLabel: string;
  originalPriceLabel?: string;
}

export interface SdkworkSubscriptionCatalogMemberSummaryModel {
  membershipTierKey: string;
  planRank: number | null;
}

interface PlanRankDisplayConfig {
  membershipTierKey: string;
  nameKey: string;
}

const PLAN_RANK_DISPLAY: Record<number, PlanRankDisplayConfig> = {
  1: { membershipTierKey: "pro", nameKey: "basic_plan" },
  2: { membershipTierKey: "peak", nameKey: "pro_plan" },
  3: { membershipTierKey: "peak", nameKey: "peak_plan" },
  4: { membershipTierKey: "super", nameKey: "super_plan" },
};

const SUPER_RANK = 4;

type ComparisonValueResolver = (
  rank: number,
  benefits: readonly RemoteMembershipCatalogBenefit[],
) => SdkworkSubscriptionCatalogComparisonCell;

interface ComparisonBenefitRow {
  benefitKeys: readonly string[];
  categoryLabel: string;
  label: string;
  valueForRank: ComparisonValueResolver;
}

function findBenefit(
  benefits: readonly RemoteMembershipCatalogBenefit[],
  benefitKey: string,
): RemoteMembershipCatalogBenefit | undefined {
  return benefits.find((benefit) => toSdkworkMembershipOptionalString(benefit.benefitKey) === benefitKey);
}

function hasActiveBenefit(
  benefits: readonly RemoteMembershipCatalogBenefit[],
  benefitKey: string,
): boolean {
  const benefit = findBenefit(benefits, benefitKey);
  if (!benefit) return false;
  const displayValue = toSdkworkMembershipOptionalString(benefit.displayValue);
  if (displayValue) return true;
  const usageLimit = toNullableSdkworkMembershipNumber(benefit.usageLimit);
  return Boolean(usageLimit && usageLimit > 0);
}

function findBenefitDisplayValue(
  benefits: readonly RemoteMembershipCatalogBenefit[],
  benefitKey: string,
): string | undefined {
  const benefit = findBenefit(benefits, benefitKey);
  if (!benefit) return undefined;
  return toSdkworkMembershipOptionalString(benefit.displayValue);
}

/** Returns true when the benefit is present in the data; otherwise applies a
 * rank-based fallback that matches the static comparison table. */
function booleanValueWithFallback(
  benefits: readonly RemoteMembershipCatalogBenefit[],
  benefitKey: string,
  rank: number,
): SdkworkSubscriptionCatalogComparisonCell {
  if (hasActiveBenefit(benefits, benefitKey)) return true;
  if (rank === SUPER_RANK) return true;
  return rank > 0;
}

/** Returns the text display value from benefit data; otherwise applies a
 * rank-based fallback. */
function textValueWithFallback(
  benefits: readonly RemoteMembershipCatalogBenefit[],
  benefitKey: string,
  rank: number,
  fallback: (rank: number) => string,
): SdkworkSubscriptionCatalogComparisonCell {
  const value = findBenefitDisplayValue(benefits, benefitKey);
  if (value) return value;
  return fallback(rank);
}

const COMPARE_BENEFIT_ROWS: ReadonlyArray<ComparisonBenefitRow> = [
  // ── 算力积分 ──────────────────────────────────────────────
  {
    benefitKeys: ["platform_free_points"],
    categoryLabel: "算力积分",
    label: "平台免费算力积分",
    valueForRank: (rank, benefits) =>
      textValueWithFallback(benefits, "platform_free_points", rank, (r) =>
        r === 0 ? "每日登陆免费算力积分" : "每日登录赠送算力积分",
      ),
  },
  {
    benefitKeys: ["purchased_points"],
    categoryLabel: "算力积分",
    label: "充值购买算力积分",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "purchased_points", rank),
  },
  {
    benefitKeys: ["daily_points"],
    categoryLabel: "算力积分",
    label: "订阅会员算力积分",
    valueForRank: (rank, benefits) => {
      if (rank === SUPER_RANK && !hasActiveBenefit(benefits, "daily_points")) {
        return "每月7,499算力积分";
      }
      if (rank <= 0 && !hasActiveBenefit(benefits, "daily_points")) {
        return "-";
      }
      const benefit = findBenefit(benefits, "daily_points");
      const quantity = toNullableSdkworkMembershipNumber(benefit?.usageLimit);
      return quantity ? `每月${formatSdkworkMembershipPoints(quantity, "zh-CN")}算力积分` : "-";
    },
  },
  // ── 视频生成 ──────────────────────────────────────────
  {
    benefitKeys: ["seedance_vip_model"],
    categoryLabel: "视频生成",
    label: "seedance2.0 VIP模型",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "seedance_vip_model", rank),
  },
  {
    benefitKeys: ["seedance_pro_model"],
    categoryLabel: "视频生成",
    label: "seedance1.5 Pro模型",
    valueForRank: (rank, benefits) =>
      textValueWithFallback(benefits, "seedance_pro_model", rank, (r) =>
        r === 0 ? "-" : "8折算力积分",
      ),
  },
  {
    benefitKeys: ["standard_queue", "fast_queue", "vip_queue"],
    categoryLabel: "视频生成",
    label: "视频生成专享加速",
    valueForRank: (rank, benefits) => {
      for (const key of ["vip_queue", "fast_queue", "standard_queue"]) {
        const value = findBenefitDisplayValue(benefits, key);
        if (value) return value;
      }
      if (rank <= 0) return "-";
      if (rank === SUPER_RANK) return "快速生成通道";
      return rank <= 2 ? "标准生成通道" : "快速生成通道";
    },
  },
  {
    benefitKeys: ["video_lip_sync"],
    categoryLabel: "视频生成",
    label: "视频对口型",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "video_lip_sync", rank),
  },
  {
    benefitKeys: ["video_hd"],
    categoryLabel: "视频生成",
    label: "视频高清",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "video_hd", rank),
  },
  {
    benefitKeys: ["video_frame_interp"],
    categoryLabel: "视频生成",
    label: "视频补帧",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "video_frame_interp", rank),
  },
  // ── 图片生成 ──────────────────────────────────────────
  {
    benefitKeys: ["image_4k_free"],
    categoryLabel: "图片生成",
    label: "图片 4.0 限时免费",
    valueForRank: (rank, benefits) =>
      textValueWithFallback(benefits, "image_4k_free", rank, (r) => {
        if (r <= 0) return "-";
        if (r === SUPER_RANK) return "2K/4K";
        return r <= 2 ? "2K" : "2K/4K";
      }),
  },
  {
    benefitKeys: ["smart_upscale"],
    categoryLabel: "图片生成",
    label: "智能超清",
    valueForRank: (rank, benefits) =>
      textValueWithFallback(benefits, "smart_upscale", rank, (r) => {
        if (r <= 0) return "-";
        if (r === SUPER_RANK) return "4K/8K";
        return r <= 2 ? "4K" : "4K/8K";
      }),
  },
  // ── 全局能力 ──────────────────────────────────────────
  {
    benefitKeys: ["no_watermark"],
    categoryLabel: "全局能力",
    label: "去除品牌水印",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "no_watermark", rank),
  },
  {
    benefitKeys: ["generation_acceleration"],
    categoryLabel: "全局能力",
    label: "生成加速",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "generation_acceleration", rank),
  },
  {
    benefitKeys: ["vip_support"],
    categoryLabel: "全局能力",
    label: "无忧退款",
    valueForRank: (rank, benefits) => booleanValueWithFallback(benefits, "vip_support", rank),
  },
];

export function resolvePlanRankFromPackage(
  pkg: RemoteMembershipCatalogPackage,
  plans: readonly RemoteMembershipCatalogPlan[],
): number {
  const planName = toSdkworkMembershipOptionalString(pkg.planName ?? pkg.levelName);
  if (planName) {
    const matchedPlan = plans.find((plan) => toSdkworkMembershipOptionalString(plan.name) === planName);
    if (matchedPlan) {
      return toSdkworkMembershipNumber(matchedPlan.rank ?? matchedPlan.id);
    }
    if (planName.includes("基础")) {
      return 1;
    }
    if (planName.includes("标准")) {
      return 2;
    }
    if (planName.includes("高级")) {
      return 3;
    }
    if (planName.includes("超级")) {
      return 4;
    }
  }

  const packageName = toSdkworkMembershipOptionalString(pkg.name) ?? "";
  if (packageName.includes("基础")) {
    return 1;
  }
  if (packageName.includes("标准")) {
    return 2;
  }
  if (packageName.includes("高级")) {
    return 3;
  }
  if (packageName.includes("超级")) {
    return 4;
  }

  return 0;
}

export function mapPackageGroupsToBillingCycles(
  groups: readonly RemoteMembershipCatalogPackageGroup[],
): SdkworkSubscriptionCatalogBillingCycleOption[] {
  return [...groups]
    .sort(
      (left, right) =>
        toSdkworkMembershipNumber(left.sortWeight) - toSdkworkMembershipNumber(right.sortWeight)
        || toSdkworkMembershipNumber(left.id) - toSdkworkMembershipNumber(right.id),
    )
    .map((group) => ({
      discountLabel: toSdkworkMembershipOptionalString(group.description),
      label: toSdkworkMembershipOptionalString(group.name) || "Subscription",
    }));
}

function resolvePeriodLabel(durationDays: number, translate: (key: string, defaultValue?: string) => string): string {
  if (durationDays >= 365) {
    return translate("per_year_short", "每年");
  }
  if (durationDays >= 90) {
    return translate("per_quarter_short", "每季");
  }
  return translate("per_month_short", "每月");
}

function resolveMonthlyPointAllowance(pointAmount: number, durationDays: number): number {
  if (durationDays >= 365) {
    return Math.max(1, Math.round(pointAmount / 12));
  }
  if (durationDays >= 90) {
    return Math.max(1, Math.round(pointAmount / 3));
  }
  return pointAmount;
}

function resolveFeatureTemplates(
  rank: number,
  pointAmount: number,
  durationDays: number,
  translate: (key: string, defaultValue?: string) => string,
): SdkworkSubscriptionCatalogPlanFeature[] {
  if (rank === 1) {
    return [
      { text: "智能体上限", tag: "3个" },
      { text: "每日匹配次数", tag: "无限制" },
      { text: "标准算力通道", tag: translate("tag_free", "Free") },
      { text: "参与常规赛事" },
      { text: translate("worry_free_refund", "Worry-free Refund") },
    ];
  }

  if (rank === 2) {
    return [
      { text: "智能体上限", tag: "10个" },
      { text: "每日匹配次数", tag: "无限制" },
      { text: "进阶AI助手", tag: translate("tag_free", "Free") },
      { text: "高级算力通道", tag: translate("tag_free", "Free"), emptyCheck: true },
      { text: "创建专属赛事" },
      { text: translate("worry_free_refund", "Worry-free Refund") },
      { text: "商城专属折扣" },
    ];
  }

  if (rank === SUPER_RANK) {
    return [
      { text: "智能体上限", tag: "无限" },
      { text: "每日匹配次数", tag: "无限制" },
      { text: translate("privilege_match", "Fast Match"), tag: translate("tag_priority", "Priority") },
      { text: translate("quantum_compute_channel", "Quantum Compute Channel"), tag: translate("tag_free", "Free") },
      { text: translate("host_global_tournaments", "Host Global Tournaments") },
      { text: translate("worry_free_refund", "Worry-free Refund") },
      { text: translate("super_exclusive_effects", "Super Exclusive Effects") },
    ];
  }

  return [
    { text: "智能体上限", tag: "无限" },
    { text: "每日匹配次数", tag: "无限制" },
    { text: translate("privilege_match", "Fast Match"), tag: translate("tag_priority", "Priority") },
    { text: "巅峰算力通道", tag: translate("tag_free", "Free") },
    { text: "主办官方赛事" },
    { text: translate("worry_free_refund", "Worry-free Refund") },
    { text: "巅峰专属特效" },
  ];
}

function formatPriceLabel(value: number | null): string {
  if (value === null) {
    return "--";
  }
  return (
    formatMoney(value, {
      currency: "CNY",
      locale: "zh-CN",
      mode: "symbol",
      minFractionDigits: 0,
      maxFractionDigits: 2,
    }) ?? formatSdkworkMembershipPoints(value, "zh-CN")
  );
}

function formatOriginalPriceLabel(value: number | null): string {
  if (value === null) {
    return "";
  }
  return formatSdkworkMembershipCurrencyCny(value, "zh-CN");
}

function resolveButtonStyle(disabled: boolean): string {
  return disabled
    ? "bg-zinc-100 dark:bg-zinc-800 text-zinc-400 dark:text-zinc-500 cursor-not-allowed"
    : "bg-zinc-900 dark:bg-white text-white dark:text-zinc-900 hover:bg-zinc-800 dark:hover:bg-zinc-100";
}

export function mapPackagesToPlanCards(
  packages: readonly RemoteMembershipCatalogPackage[],
  plans: readonly RemoteMembershipCatalogPlan[],
  memberSummary: SdkworkSubscriptionCatalogMemberSummaryModel | null,
  translate: (key: string, defaultValue?: string) => string,
): SdkworkSubscriptionCatalogPlanCardModel[] {
  const cards = [...packages]
    .sort(
      (left, right) =>
        toSdkworkMembershipNumber(left.sortWeight) - toSdkworkMembershipNumber(right.sortWeight)
        || toSdkworkMembershipNumber(left.id) - toSdkworkMembershipNumber(right.id),
    )
    .map((pkg) => {
      const packageNumericId = toSdkworkMembershipNumber(pkg.id);
      const rank = resolvePlanRankFromPackage(pkg, plans);
      const display = PLAN_RANK_DISPLAY[rank] ?? PLAN_RANK_DISPLAY[1];
      const priceCny = toNullableSdkworkMembershipNumber(pkg.price);
      const originalPriceCny = toNullableSdkworkMembershipNumber(pkg.originalPrice);
      const pointAmount = toSdkworkMembershipNumber(pkg.pointAmount);
      const durationDays = toSdkworkMembershipNumber(pkg.durationDays, 30);
      // Decide the lifecycle action by concrete plan rank, not by the display
      // tier key: ranks 2 and 3 share the "peak" key, so a key comparison
      // wrongly marked the rank-3 plan as the current plan for a rank-2 member
      // and blocked the upgrade. `planRank === currentRank` means "renew this
      // plan" (the card stays clickable); only a lower rank is unsupported
      // (downgrade is rejected by the backend).
      const currentRank = memberSummary?.planRank ?? null;
      const hasCurrentRank = currentRank !== null && currentRank > 0;
      const isCurrentPlan = hasCurrentRank
        ? rank === currentRank
        : memberSummary?.membershipTierKey === display.membershipTierKey;
      const isDowngrade = hasCurrentRank && rank > 0 && rank < currentRank;
      const disabled =
        isDowngrade
        || display.membershipTierKey === SDKWORK_SUBSCRIPTION_CATALOG_UNAVAILABLE_TIER_KEY;
      const priceLabel = formatPriceLabel(priceCny);
      const originalPriceLabel = originalPriceCny ? formatOriginalPriceLabel(originalPriceCny) : "";
      const discountTag = Array.isArray(pkg.tags) ? pkg.tags[0] : undefined;
      const buttonText = isDowngrade
        ? translate("downgrade_unavailable", "暂不支持降级")
        : isCurrentPlan && !disabled
          ? translate("renew_plan", "续费")
          : disabled
            ? translate("current_plan", "当前计划")
            : discountTag
              ? `${priceLabel} ${discountTag}`
              : priceLabel;

      return {
        buttonStyle: resolveButtonStyle(disabled),
        buttonText,
        disabled,
        features: resolveFeatureTemplates(rank, pointAmount, durationDays, translate),
        id: String(packageNumericId),
        membershipTierKey: display.membershipTierKey,
        name: translate(display.nameKey, pkg.name || "Membership"),
        originalPriceLabel,
        packageNumericId,
        packagePeriodLabel: resolvePeriodLabel(durationDays, translate),
        pointsAllowanceLabel: `${formatSdkworkMembershipPoints(
          resolveMonthlyPointAllowance(pointAmount, durationDays),
          "zh-CN",
        )} 算力积分/月`,
        pointsConversionLabel: priceCny
          ? `换算¥10=${Math.max(1, Math.round(pointAmount / Math.max(priceCny, 1) * 10))}算力积分`
          : "",
        priceLabel,
        subtitle: pkg.description || "",
      };
    });

  return cards;
}

export function mapPackagesToTierColumns(
  packages: readonly RemoteMembershipCatalogPackage[],
  plans: readonly RemoteMembershipCatalogPlan[],
  memberSummary: SdkworkSubscriptionCatalogMemberSummaryModel | null,
  translate: (key: string, defaultValue?: string) => string,
): SdkworkSubscriptionCatalogTierColumnModel[] {
  return [...packages]
    .sort(
      (left, right) =>
        toSdkworkMembershipNumber(left.sortWeight) - toSdkworkMembershipNumber(right.sortWeight)
        || toSdkworkMembershipNumber(left.id) - toSdkworkMembershipNumber(right.id),
    )
    .map((pkg) => {
      const packageNumericId = toSdkworkMembershipNumber(pkg.id);
      const rank = resolvePlanRankFromPackage(pkg, plans);
      const display = PLAN_RANK_DISPLAY[rank] ?? PLAN_RANK_DISPLAY[1];
      const priceCny = toNullableSdkworkMembershipNumber(pkg.price);
      const originalPriceCny = toNullableSdkworkMembershipNumber(pkg.originalPrice);
      const durationDays = toSdkworkMembershipNumber(pkg.durationDays, 30);
      const currentRank = memberSummary?.planRank ?? null;
      const hasCurrentRank = currentRank !== null && currentRank > 0;
      const isCurrentPlan = hasCurrentRank
        ? rank === currentRank
        : memberSummary?.membershipTierKey === display.membershipTierKey;
      const isDowngrade = hasCurrentRank && rank > 0 && rank < currentRank;
      const priceLabel = formatPriceLabel(priceCny);
      const discountTag = Array.isArray(pkg.tags) ? pkg.tags[0] : undefined;

      return {
        buttonDisabled: isDowngrade,
        buttonText: isDowngrade
          ? translate("downgrade_unavailable", "暂不支持降级")
          : isCurrentPlan
            ? translate("renew_plan", "续费")
          : discountTag
            ? `¥${priceLabel} ${discountTag}`
            : `¥${priceLabel} ${translate("first_year_60", "首年6折")}`,
        isCurrentPlan,
        membershipTierKey: display.membershipTierKey,
        name: translate(
          rank === 2 ? "standard_plan" : rank === 3 ? "premium_plan" : rank === 4 ? "super_plan" : "basic_plan",
          pkg.name || "Membership",
        ),
        packageId: String(packageNumericId),
        packageNumericId,
        packagePeriodLabel: resolvePeriodLabel(durationDays, translate),
        priceLabel,
        originalPriceLabel: originalPriceCny ? formatOriginalPriceLabel(originalPriceCny) : undefined,
      };
    });
}

export function buildComparisonCategories(
  benefitsByRank: Readonly<Record<number, readonly RemoteMembershipCatalogBenefit[]>>,
): SdkworkSubscriptionCatalogComparisonCategory[] {
  const categories = new Map<string, SdkworkSubscriptionCatalogComparisonCategory>();

  for (const row of COMPARE_BENEFIT_ROWS) {
    const category = categories.get(row.categoryLabel) ?? {
      categoryLabel: row.categoryLabel,
      rows: [],
    };
    category.rows.push({
      benefitLabel: row.label,
      values: [0, 1, 2, 3, 4].map((rank) => row.valueForRank(rank, benefitsByRank[rank] ?? [])),
    });
    categories.set(row.categoryLabel, category);
  }

  return [...categories.values()];
}

export function resolveMemberSummaryFromPlanRank(planRank: number | null): SdkworkSubscriptionCatalogMemberSummaryModel {
  if (planRank === null || planRank <= 0) {
    return { membershipTierKey: "free", planRank: planRank ?? 0 };
  }

  const display = PLAN_RANK_DISPLAY[planRank];
  return {
    membershipTierKey: display?.membershipTierKey ?? "pro",
    planRank,
  };
}
