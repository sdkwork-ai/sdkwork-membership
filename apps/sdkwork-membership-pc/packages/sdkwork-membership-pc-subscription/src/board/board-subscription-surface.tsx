import { useEffect, useMemo, useState } from "react";
import { RefreshCw, UsersRound } from "lucide-react";
import { EmptyState, LoadingBlock, StatusNotice } from "@sdkwork/ui-pc-react";
import { SdkworkSubscriptionCatalogPlanCard } from "../components/subscription-catalog-plan-card";
import type { SdkworkSubscriptionCatalogPlanCardFeature } from "../components/subscription-catalog-plan-card";
import { SdkworkProgramContactPanel } from "../program-contact";

import {
  formatBoardPackagePrice,
  loadSdkworkBoardCatalog,
  resolveBoardMembershipTierKey,
  type SdkworkBoardBenefit,
  type SdkworkBoardCatalog,
  type SdkworkBoardPackage,
  type SdkworkBoardPackageSelection,
  type SdkworkBoardProgram,
  type SdkworkBoardProgramTier,
} from "./board-subscription";

export interface SdkworkBoardSubscriptionSurfaceProps {
  /** Program projection already read by the page (switch + per-tier caps). */
  program: SdkworkBoardProgram;
  translate: (key: string, defaultValue: string) => string;
  locale?: string;
  refreshToken?: number;
  onSelectPackage: (selection: SdkworkBoardPackageSelection) => void;
}

interface BoardCard {
  pkg: SdkworkBoardPackage;
  tier: SdkworkBoardProgramTier | undefined;
  benefits: readonly SdkworkBoardBenefit[];
}

/**
 * Private board membership purchase surface.
 *
 * The private board is a community membership: one annual one-time package
 * whose benefits are the verified community, closed-door sessions, peer
 * advisory, and resource introductions. It keeps its own program switch and
 * per-tier cap, exactly like the angel qualification.
 */
export function SdkworkBoardSubscriptionSurface({
  program: initialProgram,
  translate,
  locale = "zh-CN",
  refreshToken = 0,
  onSelectPackage,
}: SdkworkBoardSubscriptionSurfaceProps) {
  const [catalog, setCatalog] = useState<SdkworkBoardCatalog | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [reloadToken, setReloadToken] = useState(0);

  useEffect(() => {
    let active = true;
    setIsLoading(true);
    setFailed(false);
    void loadSdkworkBoardCatalog().then((loaded) => {
      if (!active) {
        return;
      }
      setCatalog(loaded);
      setFailed(loaded === null);
      setIsLoading(false);
    });
    return () => {
      active = false;
    };
  }, [reloadToken, refreshToken]);

  const program = catalog?.program ?? initialProgram;
  const cards = useMemo<BoardCard[]>(() => {
    const packages = (catalog?.groups ?? []).flatMap((group) => group.packages);
    return [...packages]
      .sort((left, right) => left.planRank - right.planRank || left.numericId - right.numericId)
      .map((pkg) => ({
        pkg,
        tier: program.tiers.find((tier) => tier.planRank === pkg.planRank),
        benefits: catalog?.benefitsByRank[pkg.planRank] ?? [],
      }));
  }, [catalog?.benefitsByRank, catalog?.groups, program.tiers]);
  const soldOutTiers = cards.filter(({ tier }) => tier !== undefined && !tier.purchasable);
  const allSoldOut = cards.length > 0 && soldOutTiers.length === cards.length;
  const someSoldOut = soldOutTiers.length > 0 && !allSoldOut;

  /**
   * The membership term the buyer is paying for. The catalog stores it in days
   * (a board seat is sold for one year today, but the operator can change that
   * in the admin console), so year-scale terms read as years and anything
   * shorter keeps its day count instead of rounding down to a single number.
   */
  function resolvePeriodLabel(pkg: SdkworkBoardPackage): string {
    const days = pkg.durationDays;
    if (days <= 0) {
      return translate("token_plan.board.perTerm", "按期");
    }
    if (days >= 365 && days % 365 === 0) {
      const years = days / 365;
      return `${years} ${years === 1
        ? translate("token_plan.board.yearUnitOne", "年")
        : translate("token_plan.board.yearUnit", "年")}`;
    }
    return `${days} ${days === 1
      ? translate("token_plan.board.dayUnitOne", "天")
      : translate("token_plan.board.dayUnit", "天")}`;
  }

  function resolveRightLabel(benefit: SdkworkBoardBenefit): string {
    const included = benefit.displayValue.trim().toLowerCase() !== "none";
    if (included) {
      return benefit.displayValue && benefit.displayValue.toLowerCase() !== "included"
        ? `${benefit.name} ${benefit.displayValue}`
        : benefit.name;
    }
    return `${translate("token_plan.board.notIncluded", "不含")} ${benefit.name}`;
  }

  function resolveButtonLabel(tier: SdkworkBoardProgramTier | undefined): string {
    if (!program.enabled) {
      return translate("token_plan.board.disabled", "暂未开放");
    }
    if (tier !== undefined && !tier.purchasable) {
      return translate("token_plan.board.soldOut", "名额已满");
    }
    return translate("token_plan.board.buy", "立即加入");
  }

  if (!program.enabled) return null;
  if (!program.enabled || (catalog !== null && cards.length === 0)) return null;

  return (
    <section className="mx-auto w-full max-w-7xl px-6 pb-10" data-board-subscription-surface>
      <div className="rounded-3xl border border-[color-mix(in_srgb,var(--sdk-color-brand-primary)_32%,transparent)] bg-gradient-to-br from-[color-mix(in_srgb,var(--sdk-color-brand-primary)_10%,var(--sdk-color-surface-panel))] to-[var(--sdk-color-surface-panel)] p-6">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="flex items-start gap-3">
            <span className="mt-0.5 flex h-10 w-10 items-center justify-center rounded-2xl bg-[color-mix(in_srgb,var(--sdk-color-brand-primary)_16%,transparent)] text-[var(--sdk-color-brand-primary)]">
              <UsersRound aria-hidden="true" className="h-5 w-5" />
            </span>
            <div>
              <h2 className="text-xl font-bold text-[var(--sdk-color-text-primary)]">
                {translate("token_plan.board.title", "私董会会员")}
              </h2>
              <p className="mt-1 max-w-2xl text-sm text-[var(--sdk-color-text-secondary)]">
                {translate(
                  "token_plan.board.subtitle",
                  "与同量级的一号位，把关键决策做对。三档会籍，按你当下最需要的深度选择。",
                )}
              </p>
            </div>
          </div>
          <div className="rounded-2xl border border-[color-mix(in_srgb,var(--sdk-color-brand-primary)_24%,transparent)] bg-[var(--sdk-color-surface-panel)] px-4 py-2 text-right text-sm shadow-sm">
            <div className="font-semibold text-[var(--sdk-color-brand-primary)]">
              {translate("token_plan.board.tierCaps", "名额有限")}
            </div>
            <div className="mt-0.5 text-xs text-[var(--sdk-color-text-muted)]">
              {translate("token_plan.board.tierCapsHint", "各档独立限员，售完即止")}
            </div>
          </div>
        </div>

        <p className="mt-4 rounded-2xl border border-[var(--sdk-color-border-subtle)] bg-[var(--sdk-color-surface-panel-muted)] px-4 py-3 text-xs leading-relaxed text-[var(--sdk-color-text-muted)]">
          {translate(
            "token_plan.board.scopeNotice",
            "私董会会籍仅提供经营学习、同侪小组、私董教练与资源对接；不含投资、融资、股权、退出/跟投/回购等权益，也不赠送平台额度。",
          )}
        </p>

        {program.enabled && allSoldOut ? (
          <div className="mt-4">
            <StatusNotice title={translate("token_plan.board.soldOutTitle", "本期名额已满")} tone="warning">
              {translate(
                "token_plan.board.soldOutHint",
                "当前私董会会员名额已满，请联系平台了解下一期。",
              )}
            </StatusNotice>
          </div>
        ) : null}

        {program.enabled && someSoldOut ? (
          <div className="mt-4">
            <StatusNotice
              title={translate("token_plan.board.partialSoldOutTitle", "部分档位名额已满")}
              tone="warning"
            >
              {translate(
                "token_plan.board.partialSoldOutHint",
                "已满档位不可继续购买，其他档位仍可正常加入。",
              )}
            </StatusNotice>
          </div>
        ) : null}
      </div>

      {isLoading ? (
        <div className="px-2 py-10">
          <LoadingBlock label={translate("token_plan.board.loading", "正在加载私董会会员套餐…")} />
        </div>
      ) : null}

      {failed && !isLoading ? (
        <div className="px-2 py-10">
          <StatusNotice title={translate("token_plan.board.loadFailed", "私董会会员套餐加载失败")} tone="danger">
            <button
              className="mt-2 inline-flex items-center gap-1.5 rounded-lg bg-zinc-900 px-4 py-1.5 text-sm font-medium text-white hover:bg-zinc-800 dark:bg-white dark:text-zinc-900"
              onClick={() => setReloadToken((current) => current + 1)}
              type="button"
            >
              <RefreshCw aria-hidden="true" className="h-4 w-4" />
              {translate("token_plan.board.retry", "重试")}
            </button>
          </StatusNotice>
        </div>
      ) : null}

      {!isLoading && !failed && cards.length === 0 ? (
        <div className="px-2 py-10">
          <EmptyState description={translate("token_plan.board.empty", "暂无可加入的私董会会员套餐。")} />
        </div>
      ) : null}

      {/* One package keeps the whole track: a lone card in a two-column grid
       * leaves an empty second track on a wide catalog. */}
      {!isLoading && !failed && cards.length > 0 ? (
        <div className={`mt-6 grid grid-cols-1 gap-6 ${
          cards.length > 2 ? "md:grid-cols-2 xl:grid-cols-3" : cards.length > 1 ? "md:grid-cols-2" : ""
        }`}>
          {cards.map(({ pkg, tier, benefits }) => {
            const priceLabel = formatBoardPackagePrice(pkg.price, locale);
            const originalPriceLabel = pkg.originalPrice
              ? formatBoardPackagePrice(pkg.originalPrice, locale)
              : undefined;
            const disabled = !program.enabled || tier === undefined || !tier.purchasable;
            const remaining = tier && tier.maxMembers > 0
              ? Math.max(tier.maxMembers - tier.memberCount, 0)
              : null;
            const highlightLabel = remaining === null
              ? translate("token_plan.board.unlimitedSlots", "名额不限")
              : `${translate("token_plan.board.remaining", "剩余名额")} ${remaining}`;
            const capacityLabel = tier && tier.maxMembers > 0
              ? `${translate("token_plan.board.capacity", "名额上限")} ${tier.maxMembers}`
              : translate("token_plan.board.noCap", "未设置上限");
            const termLabel = `${translate("token_plan.board.termLabel", "会员年限")} ${resolvePeriodLabel(pkg)}`;
            const giftQuotaLabel = pkg.giftQuotaAmount > 0
              ? translate("token_plan.board.giftQuota", "赠送平台 AI 额度")
                + ` ${pkg.giftQuotaAmount.toLocaleString(locale)}`
              : translate("token_plan.board.noGiftQuota", "不赠送平台额度");
            const features: SdkworkSubscriptionCatalogPlanCardFeature[] = [
              {
                included: pkg.giftQuotaAmount > 0,
                text: giftQuotaLabel,
              },
              ...benefits.map((benefit) => ({
                included: benefit.displayValue.trim().toLowerCase() !== "none",
                text: resolveRightLabel(benefit),
              })),
            ];
            return (
              <SdkworkSubscriptionCatalogPlanCard
                actionDisabled={disabled}
                actionLabel={resolveButtonLabel(tier)}
                dataAttributes={{ "data-board-package": pkg.id }}
                description={pkg.description}
                features={features}
                highlightLabel={highlightLabel}
                highlightSecondary={`${termLabel} · ${capacityLabel}`}
                key={pkg.id}
                name={pkg.name}
                onAction={() => {
                  onSelectPackage({
                    packageId: pkg.id,
                    packageNumericId: pkg.numericId,
                    name: pkg.name,
                    priceLabel,
                    ...(originalPriceLabel ? { originalPriceLabel } : {}),
                    periodLabel: resolvePeriodLabel(pkg),
                    durationDays: pkg.durationDays,
                    membershipTierKey: resolveBoardMembershipTierKey(pkg.planRank),
                  });
                }}
                originalPriceLabel={originalPriceLabel}
                periodLabel={resolvePeriodLabel(pkg)}
                priceLabel={priceLabel}
                recommended={pkg.recommended}
                recommendedLabel={translate("token_plan.board.recommended", "推荐")}
                tags={pkg.tags}
                tone="brand"
              />
            );
          })}
        </div>
      ) : null}

      <SdkworkProgramContactPanel contact={program.contact} translate={translate} />
    </section>
  );
}
