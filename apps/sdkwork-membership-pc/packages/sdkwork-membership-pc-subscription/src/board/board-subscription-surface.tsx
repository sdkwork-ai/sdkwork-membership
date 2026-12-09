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

  function resolvePeriodLabel(pkg: SdkworkBoardPackage): string {
    if (pkg.durationDays >= 365) {
      return translate("token_plan.board.perYear", "一年期");
    }
    return translate("token_plan.board.perTerm", "按期");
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

  return (
    <section className="mx-auto w-full max-w-7xl px-6 pb-10" data-board-subscription-surface>
      <div className="rounded-3xl border border-indigo-200 bg-gradient-to-br from-indigo-50 to-white p-6 dark:border-indigo-500/20 dark:from-indigo-500/10 dark:to-zinc-950">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="flex items-start gap-3">
            <span className="mt-0.5 flex h-10 w-10 items-center justify-center rounded-2xl bg-indigo-100 text-indigo-700 dark:bg-indigo-500/15 dark:text-indigo-300">
              <UsersRound aria-hidden="true" className="h-5 w-5" />
            </span>
            <div>
              <h2 className="text-xl font-bold text-zinc-900 dark:text-white">
                {translate("token_plan.board.title", "私董会会员")}
              </h2>
              <p className="mt-1 max-w-2xl text-sm text-zinc-600 dark:text-zinc-400">
                {translate(
                  "token_plan.board.subtitle",
                  "加入经实名认证的私董会社群，参与闭门沙龙、同侪私董顾问与资源对接。",
                )}
              </p>
            </div>
          </div>
          <div className="rounded-2xl bg-white/80 px-4 py-2 text-right text-sm shadow-sm dark:bg-white/5">
            <div className="font-semibold text-indigo-700 dark:text-indigo-300">
              {translate("token_plan.board.tierCaps", "名额有限")}
            </div>
            <div className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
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

      {!isLoading && !failed && cards.length > 0 ? (
        <div className="mt-6 grid grid-cols-1 gap-5 md:grid-cols-2">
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
                className="flex flex-col rounded-3xl border border-zinc-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900"
                data-board-package={pkg.id}
                key={pkg.id}
              >
                <div className="flex items-start justify-between gap-2">
                  <h3 className="text-lg font-bold text-zinc-900 dark:text-white">{pkg.name}</h3>
                  {pkg.recommended ? (
                    <span className="rounded-full bg-indigo-100 px-2 py-0.5 text-xs font-semibold text-indigo-700 dark:bg-indigo-500/15 dark:text-indigo-300">
                      {translate("token_plan.board.recommended", "推荐")}
                    </span>
                  ) : null}
                </div>
                {pkg.description ? (
                  <p className="mt-2 min-h-10 text-sm leading-relaxed text-zinc-500 dark:text-zinc-400">
                    {pkg.description}
                  </p>
                ) : null}

                <div className="mt-4 flex items-baseline gap-2">
                  <span className="text-3xl font-black text-zinc-900 dark:text-white">{priceLabel}</span>
                  <span className="text-sm text-zinc-500 dark:text-zinc-400">{resolvePeriodLabel(pkg)}</span>
                  {originalPriceLabel ? (
                    <span className="text-sm text-zinc-400 line-through dark:text-zinc-500">{originalPriceLabel}</span>
                  ) : null}
                </div>

                <div className="mt-3 flex items-center justify-between rounded-2xl border border-indigo-100 bg-indigo-50/60 px-4 py-2 text-sm dark:border-indigo-500/15 dark:bg-indigo-500/5">
                  <span className="font-medium text-indigo-800 dark:text-indigo-200">
                    {remaining === null
                      ? translate("token_plan.board.unlimitedSlots", "名额不限")
                      : `${translate("token_plan.board.remaining", "剩余名额")} ${remaining}`}
                  </span>
                  <span className="text-xs text-zinc-500 dark:text-zinc-400">
                    {tier && tier.maxMembers > 0
                      ? `${translate("token_plan.board.capacity", "名额上限")} ${tier.maxMembers}`
                      : translate("token_plan.board.noCap", "未设置上限")}
                  </span>
                </div>

                <ul className="mt-4 space-y-2 text-sm text-zinc-700 dark:text-zinc-300">
                  {benefits.map((benefit) => {
                    const included = benefit.displayValue.trim().toLowerCase() !== "none";
                    return (
                      <li className="flex items-start gap-2" key={`${pkg.id}-${benefit.key}`}>
                        {included ? (
                          <Check aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0 text-emerald-600 dark:text-emerald-400" />
                        ) : (
                          <Minus aria-hidden="true" className="mt-0.5 h-4 w-4 shrink-0 text-zinc-300 dark:text-zinc-600" />
                        )}
                        <span>{resolveRightLabel(benefit)}</span>
                      </li>
                    );
                  })}
                </ul>

                <div className="mt-4 rounded-2xl border border-zinc-100 bg-zinc-50 px-4 py-3 text-sm text-zinc-700 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-300">
                  {pkg.giftQuotaAmount > 0
                    ? translate("token_plan.board.giftQuota", "赠送平台 AI 额度")
                      + ` ${pkg.giftQuotaAmount.toLocaleString(locale)}`
                    : translate("token_plan.board.noGiftQuota", "不赠送平台额度")}
                </div>

                {pkg.tags.length > 0 ? (
                  <div className="mt-3 flex flex-wrap gap-1.5">
                    {pkg.tags.slice(0, 3).map((tag) => (
                      <span
                        className="rounded-full border border-zinc-200 px-2 py-0.5 text-xs text-zinc-500 dark:border-zinc-700 dark:text-zinc-400"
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
                      ? "cursor-not-allowed bg-zinc-100 text-zinc-400 dark:bg-zinc-800 dark:text-zinc-500"
                      : "bg-indigo-600 text-white hover:bg-indigo-700"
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
