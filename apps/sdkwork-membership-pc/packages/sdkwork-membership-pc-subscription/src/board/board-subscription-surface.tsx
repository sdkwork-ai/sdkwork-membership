import { useEffect, useMemo, useState } from "react";
import { Check, Minus, RefreshCw, UsersRound } from "lucide-react";
import { EmptyState, LoadingBlock, StatusNotice } from "@sdkwork/ui-pc-react";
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
  const hasSoldOutTier = program.enabled
    && cards.some(({ tier }) => tier !== undefined && !tier.purchasable);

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
                  "加入经实名认证的私董会社群，参与闭门沙龙、同侪私董顾问与资源对接。",
                )}
              </p>
            </div>
          </div>
          <div className="rounded-2xl border border-[color-mix(in_srgb,var(--sdk-color-brand-primary)_24%,transparent)] bg-[var(--sdk-color-surface-panel)] px-4 py-2 text-right text-sm shadow-sm">
            <div className="font-semibold text-[var(--sdk-color-brand-primary)]">
              {translate("token_plan.board.tierCaps", "名额有限")}
            </div>
            <div className="mt-0.5 text-xs text-[var(--sdk-color-text-muted)]">
              {translate("token_plan.board.tierCapsHint", "名额售完即止")}
            </div>
          </div>
        </div>

        {program.enabled && hasSoldOutTier ? (
          <div className="mt-4">
            <StatusNotice title={translate("token_plan.board.soldOutTitle", "本期名额已满")} tone="warning">
              {translate(
                "token_plan.board.soldOutHint",
                "当前私董会会员名额已满，请联系平台了解下一期。",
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
        <div className={`mt-6 grid grid-cols-1 gap-5 ${cards.length > 1 ? "md:grid-cols-2" : ""}`}>
          {cards.map(({ pkg, tier, benefits }) => {
            const priceLabel = formatBoardPackagePrice(pkg.price, locale);
            const originalPriceLabel = pkg.originalPrice
              ? formatBoardPackagePrice(pkg.originalPrice, locale)
              : undefined;
            const disabled = !program.enabled || tier === undefined || !tier.purchasable;
            const remaining = tier && tier.maxMembers > 0
              ? Math.max(tier.maxMembers - tier.memberCount, 0)
              : null;
            return (
              <article
                className="flex flex-col rounded-3xl border border-[var(--sdk-color-border-subtle)] bg-[var(--sdk-color-surface-panel)] p-6 shadow-sm"
                data-board-package={pkg.id}
                key={pkg.id}
              >
                <div className="flex items-start justify-between gap-2">
                  <h3 className="text-lg font-bold text-[var(--sdk-color-text-primary)]">{pkg.name}</h3>
                  {pkg.recommended ? (
                    <span className="rounded-full bg-[color-mix(in_srgb,var(--sdk-color-brand-primary)_14%,transparent)] px-2 py-0.5 text-xs font-semibold text-[var(--sdk-color-brand-primary)]">
                      {translate("token_plan.board.recommended", "推荐")}
                    </span>
                  ) : null}
                </div>
                {pkg.description ? (
                  <p className="mt-2 min-h-10 text-sm leading-relaxed text-[var(--sdk-color-text-secondary)]">
                    {pkg.description}
                  </p>
                ) : null}

                <div className="mt-4 flex items-baseline gap-2">
                  <span className="text-3xl font-black text-[var(--sdk-color-text-primary)]">{priceLabel}</span>
                  {originalPriceLabel ? (
                    <span className="text-sm text-[var(--sdk-color-text-muted)] line-through">{originalPriceLabel}</span>
                  ) : null}
                </div>

                {/* The term is the fact a buyer compares against the price, so it
                 * gets its own labelled row instead of riding beside the amount. */}
                <div className="mt-3 flex items-center justify-between rounded-2xl border border-[color-mix(in_srgb,var(--sdk-color-brand-primary)_22%,transparent)] bg-[color-mix(in_srgb,var(--sdk-color-brand-primary)_8%,transparent)] px-4 py-2 text-sm">
                  <span className="font-medium text-[var(--sdk-color-text-primary)]">
                    {translate("token_plan.board.termLabel", "会员年限")}
                  </span>
                  <span className="font-semibold text-[var(--sdk-color-brand-primary)]">{resolvePeriodLabel(pkg)}</span>
                </div>

                <div className="mt-3 flex items-center justify-between rounded-2xl border border-[color-mix(in_srgb,var(--sdk-color-brand-primary)_22%,transparent)] bg-[color-mix(in_srgb,var(--sdk-color-brand-primary)_8%,transparent)] px-4 py-2 text-sm">
                  <span className="font-medium text-[var(--sdk-color-text-primary)]">
                    {remaining === null
                      ? translate("token_plan.board.unlimitedSlots", "名额不限")
                      : `${translate("token_plan.board.remaining", "剩余名额")} ${remaining}`}
                  </span>
                  <span className="text-xs text-[var(--sdk-color-text-muted)]">
                    {tier && tier.maxMembers > 0
                      ? `${translate("token_plan.board.capacity", "名额上限")} ${tier.maxMembers}`
                      : translate("token_plan.board.noCap", "未设置上限")}
                  </span>
                </div>

                <ul className="mt-4 space-y-2 text-sm text-[var(--sdk-color-text-secondary)]">
                  {benefits.map((benefit) => {
                    const included = benefit.displayValue.trim().toLowerCase() !== "none";
                    return (
                      <li className="flex items-start gap-2" key={`${pkg.id}-${benefit.key}`}>
                        {included ? (
                          <Check aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0 text-[var(--sdk-color-state-success)]" />
                        ) : (
                          <Minus aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0 text-[var(--sdk-color-text-muted)]" />
                        )}
                        <span>{resolveRightLabel(benefit)}</span>
                      </li>
                    );
                  })}
                </ul>

                <div className="mt-4 rounded-2xl border border-[var(--sdk-color-border-subtle)] bg-[var(--sdk-color-surface-panel-muted)] px-4 py-3 text-sm text-[var(--sdk-color-text-secondary)]">
                  {pkg.giftQuotaAmount > 0
                    ? translate("token_plan.board.giftQuota", "赠送平台 AI 额度")
                      + ` ${pkg.giftQuotaAmount.toLocaleString(locale)}`
                    : translate("token_plan.board.noGiftQuota", "不赠送平台额度")}
                </div>

                {pkg.tags.length > 0 ? (
                  <div className="mt-3 flex flex-wrap gap-1.5">
                    {pkg.tags.slice(0, 3).map((tag) => (
                      <span
                        className="rounded-full border border-[var(--sdk-color-border-subtle)] px-2 py-0.5 text-xs text-[var(--sdk-color-text-muted)]"
                        key={`${pkg.id}-${tag}`}
                      >
                        {tag}
                      </span>
                    ))}
                  </div>
                ) : null}

                <button
                  className={`mt-5 w-full rounded-full py-3 text-sm font-bold transition-colors ${
                    disabled
                      ? "cursor-not-allowed bg-[var(--sdk-color-surface-panel-muted)] text-[var(--sdk-color-text-muted)]"
                      : "bg-[var(--sdk-color-brand-primary)] text-[var(--sdk-color-text-inverse)] hover:bg-[var(--sdk-color-brand-primary-hover)]"
                  }`}
                  disabled={disabled}
                  onClick={() => {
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
                  type="button"
                >
                  {resolveButtonLabel(tier)}
                </button>
              </article>
            );
          })}
        </div>
      ) : null}

      <SdkworkProgramContactPanel contact={program.contact} translate={translate} />
    </section>
  );
}
