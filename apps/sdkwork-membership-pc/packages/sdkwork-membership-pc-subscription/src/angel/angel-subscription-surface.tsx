import { useEffect, useMemo, useState } from "react";
import { Award, RefreshCw } from "lucide-react";
import { EmptyState, LoadingBlock, StatusNotice } from "@sdkwork/ui-pc-react";

import {
  formatAngelPackagePrice,
  loadSdkworkAngelCatalog,
  resolveAngelMembershipTierKey,
  type SdkworkAngelCatalog,
  type SdkworkAngelPackage,
  type SdkworkAngelPackageSelection,
  type SdkworkAngelProgram,
} from "./angel-subscription";

export interface SdkworkAngelSubscriptionSurfaceProps {
  /** Program projection already read by the page (switch + headcount cap). */
  program: SdkworkAngelProgram;
  translate: (key: string, defaultValue: string) => string;
  /** Display locale for money formatting; defaults to `zh-CN`. */
  locale?: string;
  /** Bumped by the host after a purchase so the headcount reloads. */
  refreshToken?: number;
  onSelectPackage: (selection: SdkworkAngelPackageSelection) => void;
}

/**
 * Angel-membership purchase surface.
 *
 * Angel membership sells an investor qualification rather than compute
 * credits, so it keeps its own catalog (the `investment` family) and card
 * treatment instead of reusing the personal Token Plan tier grid. The shared
 * checkout dialog still owns the payment protocol; this component only
 * resolves the catalog and hands the chosen package back to the page.
 */
export function SdkworkAngelSubscriptionSurface({
  program: initialProgram,
  translate,
  locale = "zh-CN",
  refreshToken = 0,
  onSelectPackage,
}: SdkworkAngelSubscriptionSurfaceProps) {
  const [catalog, setCatalog] = useState<SdkworkAngelCatalog | null>(null);
  const [isLoading, setIsLoading] = useState(true);
  const [failed, setFailed] = useState(false);
  const [reloadToken, setReloadToken] = useState(0);
  const [cycleIndex, setCycleIndex] = useState(0);

  useEffect(() => {
    let active = true;
    setIsLoading(true);
    setFailed(false);
    void loadSdkworkAngelCatalog().then((loaded) => {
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
  const groups = catalog?.groups ?? [];
  const activeGroup = groups[Math.min(cycleIndex, Math.max(groups.length - 1, 0))] ?? null;
  const remainingSlots = useMemo(
    () => (program.maxMembers > 0 ? Math.max(program.maxMembers - program.memberCount, 0) : null),
    [program.maxMembers, program.memberCount],
  );

  function resolvePeriodLabel(pkg: SdkworkAngelPackage): string {
    if (pkg.recurrenceCycle === "once") {
      return translate("token_plan.angel.perOnce", "单次购买");
    }
    if (pkg.durationDays >= 365) {
      return translate("token_plan.angel.perYear", "每年");
    }
    if (pkg.durationDays >= 90) {
      return translate("token_plan.angel.perQuarter", "每季");
    }
    return translate("token_plan.angel.perMonth", "每月");
  }

  function resolveButtonLabel(): string {
    if (!program.enabled) {
      return translate("token_plan.angel.disabled", "暂未开放");
    }
    if (!program.purchasable) {
      return translate("token_plan.angel.soldOut", "名额已满");
    }
    return translate("token_plan.angel.buy", "立即购买");
  }

  return (
    <section className="mx-auto w-full max-w-7xl px-6 pb-10" data-angel-subscription-surface>
      <div className="rounded-3xl border border-amber-200 bg-gradient-to-br from-amber-50 to-white p-6 dark:border-amber-500/20 dark:from-amber-500/10 dark:to-zinc-950">
        <div className="flex flex-wrap items-start justify-between gap-4">
          <div className="flex items-start gap-3">
            <span className="mt-0.5 flex h-10 w-10 items-center justify-center rounded-2xl bg-amber-100 text-amber-700 dark:bg-amber-500/15 dark:text-amber-300">
              <Award aria-hidden="true" className="h-5 w-5" />
            </span>
            <div>
              <h2 className="text-xl font-bold text-zinc-900 dark:text-white">
                {translate("token_plan.angel.title", "天使会员")}
              </h2>
              <p className="mt-1 max-w-2xl text-sm text-zinc-600 dark:text-zinc-400">
                {translate(
                  "token_plan.angel.subtitle",
                  "购买天使投资人出资资格，参与平台路演项目，并可按档位获得跟投或领投资格。",
                )}
              </p>
            </div>
          </div>
          <div className="rounded-2xl bg-white/80 px-4 py-2 text-right text-sm shadow-sm dark:bg-white/5">
            <div className="font-semibold text-amber-700 dark:text-amber-300">
              {remainingSlots === null
                ? translate("token_plan.angel.unlimitedSlots", "名额不限")
                : `${translate("token_plan.angel.remaining", "剩余名额")} ${remainingSlots}`}
            </div>
            <div className="mt-0.5 text-xs text-zinc-500 dark:text-zinc-400">
              {program.maxMembers > 0
                ? `${translate("token_plan.angel.capacity", "名额上限")} ${program.maxMembers}`
                : translate("token_plan.angel.noCap", "未设置人数上限")}
            </div>
          </div>
        </div>

        {program.enabled && !program.purchasable ? (
          <div className="mt-4">
            <StatusNotice title={translate("token_plan.angel.soldOutTitle", "本期名额已满")} tone="warning">
              {translate(
                "token_plan.angel.soldOutHint",
                "当前天使会员人数已达到管理员设置的上限，请联系平台了解后续批次。",
              )}
            </StatusNotice>
          </div>
        ) : null}
      </div>

      {isLoading ? (
        <div className="px-2 py-10">
          <LoadingBlock label={translate("token_plan.angel.loading", "正在加载天使会员套餐…")} />
        </div>
      ) : null}

      {failed && !isLoading ? (
        <div className="px-2 py-10">
          <StatusNotice title={translate("token_plan.angel.loadFailed", "天使会员套餐加载失败")} tone="danger">
            <button
              className="mt-2 inline-flex items-center gap-1.5 rounded-lg bg-zinc-900 px-4 py-1.5 text-sm font-medium text-white hover:bg-zinc-800 dark:bg-white dark:text-zinc-900"
              onClick={() => setReloadToken((current) => current + 1)}
              type="button"
            >
              <RefreshCw aria-hidden="true" className="h-4 w-4" />
              {translate("token_plan.angel.retry", "重试")}
            </button>
          </StatusNotice>
        </div>
      ) : null}

      {!isLoading && !failed && groups.length === 0 ? (
        <div className="px-2 py-10">
          <EmptyState description={translate("token_plan.angel.empty", "暂无在售的天使会员套餐。")} />
        </div>
      ) : null}

      {!isLoading && !failed && groups.length > 0 ? (
        <>
          <div className="mt-6 flex w-full min-w-0 justify-center">
            <div
              aria-label={translate("token_plan.angel.cycleLabel", "购买周期")}
              className="inline-flex max-w-full items-center gap-2 rounded-full border border-zinc-200 bg-zinc-100 p-1 dark:border-white/10 dark:bg-white/5"
              role="tablist"
            >
              {groups.map((group, index) => {
                const isActive = index === Math.min(cycleIndex, groups.length - 1);
                return (
                  <button
                    aria-selected={isActive}
                    className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-4 py-2 text-sm font-semibold transition-colors ${
                      isActive
                        ? "bg-white text-zinc-900 shadow-sm dark:bg-zinc-800 dark:text-white"
                        : "text-zinc-500 hover:text-zinc-900 dark:text-zinc-400 dark:hover:text-white"
                    }`}
                    key={group.id}
                    onClick={() => setCycleIndex(index)}
                    role="tab"
                    type="button"
                  >
                    {group.name || translate("token_plan.angel.title", "天使会员")}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="mt-6 grid grid-cols-1 gap-5 md:grid-cols-2 lg:grid-cols-3">
            {(activeGroup?.packages ?? []).map((pkg) => {
              const priceLabel = formatAngelPackagePrice(pkg.price, locale);
              const originalPriceLabel = pkg.originalPrice
                ? formatAngelPackagePrice(pkg.originalPrice, locale)
                : undefined;
              const disabled = !program.enabled || !program.purchasable;
              return (
                <article
                  className="flex flex-col rounded-3xl border border-zinc-200 bg-white p-6 shadow-sm dark:border-zinc-800 dark:bg-zinc-900"
                  data-angel-package={pkg.id}
                  key={pkg.id}
                >
                  <div className="flex items-start justify-between gap-2">
                    <h3 className="text-lg font-bold text-zinc-900 dark:text-white">{pkg.name}</h3>
                    {pkg.recommended ? (
                      <span className="rounded-full bg-amber-100 px-2 py-0.5 text-xs font-semibold text-amber-700 dark:bg-amber-500/15 dark:text-amber-300">
                        {translate("token_plan.angel.recommended", "推荐")}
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

                  <div className="mt-4 rounded-2xl border border-zinc-100 bg-zinc-50 px-4 py-3 text-sm text-zinc-700 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-300">
                    {pkg.pointAmount > 0
                      ? translate("token_plan.angel.giftQuota", "赠送平台 AI 额度") + ` ${pkg.pointAmount.toLocaleString(locale)}`
                      : translate("token_plan.angel.noGiftQuota", "不赠送平台额度")}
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
                        : "bg-zinc-900 text-white hover:bg-zinc-800 dark:bg-white dark:text-zinc-900 dark:hover:bg-zinc-100"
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
                        membershipTierKey: resolveAngelMembershipTierKey(pkg.planRank),
                      });
                    }}
                    type="button"
                  >
                    {resolveButtonLabel()}
                  </button>
                </article>
              );
            })}
          </div>
        </>
      ) : null}
    </section>
  );
}
