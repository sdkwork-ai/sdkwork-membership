import { useEffect, useState, type CSSProperties } from "react";
import { Minus, Plus, UsersRound } from "lucide-react";
import { Button, EmptyState, LoadingBlock, StatusNotice } from "@sdkwork/ui-pc-react";

import { SdkworkSubscriptionCatalogPlanCard } from "../components/subscription-catalog-plan-card";
import type { SdkworkSubscriptionCatalogPlanCardFeature } from "../components/subscription-catalog-plan-card";
import { loadSdkworkTeamPlanBenefitsByRank, type SdkworkTeamPlanBenefit } from "./team-plan-benefits";
import { resolveTeamPlanErrorCopy } from "./team-plan-error-copy";
import {
  buildTeamCycleOptions,
  clampTeamSeatCount,
  computeTeamSeatTotal,
  formatTeamCnyAmount,
  groupTeamPlanPackages,
  parseTeamSeatInput,
  resolveAdditionalSeatBounds,
  resolveDefaultAdditionalSeatCount,
  resolveDefaultTeamSeatCount,
  resolveTeamSeatBounds,
  selectTeamPlanPackage,
  type SdkworkTeamBillingCycle,
  type SdkworkTeamCycleOption,
  type SdkworkTeamSeatBounds,
} from "./team-plan-pricing";
import {
  normalizeSdkworkTeamError,
  type SdkworkTeamCheckoutAction,
  type SdkworkTeamPackage,
  type SdkworkTeamPackageGroup,
  type SdkworkTeamSubscriptionError,
} from "./team-subscription-port";
import {
  formatSdkworkTeamCopy,
  useSdkworkTeamSignedIn,
  useSdkworkTeamSurfaceRuntime,
  useSdkworkTeamTranslate,
} from "./team-surface-context";

/** One seat purchase the plan cards ask the container to start. */
export interface SdkworkTeamBuyRequest {
  /** `subscribe` starts the first team subscription; `expand` buys more seats. */
  mode: "expand" | "subscribe";
  /**
   * Order action the selected package maps to.
   *
   * `purchase` opens a new subscription, `renew` extends the active one,
   * `upgrade` moves it to a higher plan and `add_seats` grows the licensed
   * seat pool. The action is derived from the live subscription so the
   * backend's one-subscription-per-organization rule is honoured.
   */
  action: SdkworkTeamCheckoutAction;
  packageId: string;
  packageName: string;
  seats: number;
  /** `unitPrice × seats`, in CNY. */
  total: number;
  /** Billing period copy appended to the checkout summary. */
  periodLabel: string;
  /** Struck-through original amount for the checkout summary, when discounted. */
  originalPriceLabel?: string;
}

export interface SdkworkTeamPlanCardsProps {
  /**
   * Current purchased seats. Only the `subscribe` stepper uses it as a floor;
   * `expand` counts seats to ADD, so it never pre-fills the current total.
   */
  initialSeats: number;
  /**
   * `subscribe` starts the first team subscription (`purchase` with the total
   * seat count). `expand` buys additional seats for the active subscription
   * (`add_seats` with the ADDITIONAL seat count).
   */
  mode: "expand" | "subscribe";
  /** Whether the organization already holds a team subscription. */
  hasActiveSubscription?: boolean;
  /** Current plan rank from the subscription overview, when subscribed. */
  currentPlanRank?: number;
  /**
   * In expand mode, only the current subscription's plan may be topped up:
   * fulfillment rejects other plan families after payment, so cards for a
   * different plan render disabled with an explanation instead of a buy
   * button that would charge and then fail.
   */
  currentPlanId?: string;
  /** Starts the order-owned checkout; rejects with a normalized failure. */
  onBuy: (request: SdkworkTeamBuyRequest) => Promise<void>;
  /** Collapses the expand section without buying. */
  onCancel?: () => void;
  /**
   * Billing cycle the surface should open on.
   *
   * The cards forget the chosen cycle and seat counts when they unmount, and
   * the team surface unmounts across a sign-in handoff. A host that sent a
   * guest to sign in mid-purchase restores the choice by passing the package
   * the guest was about to buy; the cards then open on that package's cycle.
   */
  restorePackageId?: string;
}

/** Fallback tab label per billing cycle when the catalog serves no groups. */
const CYCLE_COPY: Record<SdkworkTeamBillingCycle, { fallback: string; key: string }> = {
  month: { fallback: "连续包月", key: "token_plan.team.billing_monthly" },
  once: { fallback: "单月购买", key: "token_plan.team.billing_single" },
  quarter: { fallback: "连续包季", key: "token_plan.team.billing_quarterly" },
  year: { fallback: "连续包年", key: "token_plan.team.billing_annual" },
};

/** Period suffix rendered after the per-seat unit price. */
const CYCLE_PERIOD_COPY: Record<SdkworkTeamBillingCycle, { fallback: string; key: string }> = {
  month: { fallback: "/ 月", key: "token_plan.team.per_period_month" },
  once: { fallback: "/ 单月", key: "token_plan.team.per_period_once" },
  quarter: { fallback: "/ 季", key: "token_plan.team.per_period_quarter" },
  year: { fallback: "/ 年", key: "token_plan.team.per_period_year" },
};

/**
 * Period suffix rendered after the per-seat points amount.
 *
 * The points line names its own period (`/年`, `/季`, `/月`, `/单月`) instead of
 * reusing the price suffix, so the credited period is explicit in every locale
 * (`{{points}} membership points per seat per year` on an English host).
 */
const CYCLE_POINTS_PERIOD_COPY: Record<SdkworkTeamBillingCycle, { fallback: string; key: string }> = {
  month: { fallback: "月", key: "token_plan.team.points_period_month" },
  once: { fallback: "单月", key: "token_plan.team.points_period_once" },
  quarter: { fallback: "季", key: "token_plan.team.points_period_quarter" },
  year: { fallback: "年", key: "token_plan.team.points_period_year" },
};

/** Explains the billing behavior of the active cycle under the tabs. */
const CYCLE_HINT_COPY: Partial<Record<SdkworkTeamBillingCycle, { fallback: string; key: string }>> = {
  once: {
    fallback: "单月购买一次性付费，不自动续费。",
    key: "token_plan.team.billing_single_hint",
  },
  quarter: {
    fallback: "按季付费，每 90 天自动续费。",
    key: "token_plan.team.billing_quarterly_hint",
  },
  year: { fallback: "按年付费立省约 17%。", key: "token_plan.team.billing_annual_hint" },
};

function teamBenefitFeatures(
  benefits: readonly SdkworkTeamPlanBenefit[],
): SdkworkSubscriptionCatalogPlanCardFeature[] {
  return benefits.map((benefit) => {
    const rawDisplay = benefit.displayValue?.trim() ?? "";
    const normalized = rawDisplay.toLowerCase();
    const excluded = normalized === "none" || normalized === "not_included";
    const generic =
      normalized === ""
      || normalized === "included"
      || normalized === "none"
      || normalized === "not_included";
    const tag = !generic
      ? rawDisplay
      : benefit.usageLimit !== undefined && benefit.usageLimit > 1
        ? benefit.usageLimit.toLocaleString("en-US")
        : undefined;
    return {
      ...(tag ? { tag } : {}),
      ...(excluded ? { included: false } : {}),
      text: benefit.name || benefit.key,
    };
  });
}

function fallbackTeamFeatures(
  copy: (key: string, fallback: string) => string,
): SdkworkSubscriptionCatalogPlanCardFeature[] {
  return [
    { text: copy("token_plan.team.benefit_billing", "一个组织一张账单") },
    { text: copy("token_plan.team.benefit_assign", "管理员可将席位分配给团队成员") },
  ];
}

/**
 * Team plan cards: one column per catalog plan, priced per seat.
 *
 * The membership catalog publishes four billing options per plan as package
 * groups (continuous annual / monthly / quarterly and a single-month purchase);
 * each group becomes one cycle tab, in the order the catalog returned them, and
 * the active tab's package group selects the package each plan card prices. A
 * host that cannot read groups still gets four tabs derived from the package
 * `recurrenceCycle`.
 *
 * The card owns the seat stepper, the computed total, and the checkout hand-off;
 * the container owns the payment dialog.
 */
export function SdkworkTeamPlanCards({
  initialSeats,
  mode,
  hasActiveSubscription = false,
  currentPlanRank,
  currentPlanId,
  onBuy,
  onCancel,
  restorePackageId,
}: SdkworkTeamPlanCardsProps) {
  const { port } = useSdkworkTeamSurfaceRuntime();
  // A guest can price a plan and pick its seat count; the purchase itself needs
  // an owner, so the card asks for sign-in instead of claiming the checkout will
  // start.
  const isSignedIn = useSdkworkTeamSignedIn();
  const copy = useSdkworkTeamTranslate();
  const [packages, setPackages] = useState<readonly SdkworkTeamPackage[]>([]);
  const [packageGroups, setPackageGroups] = useState<readonly SdkworkTeamPackageGroup[]>([]);
  const [benefitsByRank, setBenefitsByRank] = useState<
    Readonly<Record<number, readonly SdkworkTeamPlanBenefit[]>>
  >({});
  const [isLoading, setIsLoading] = useState(true);
  const [loadError, setLoadError] = useState<SdkworkTeamSubscriptionError | null>(null);
  const [reloadToken, setReloadToken] = useState(0);
  const [activeCycleKey, setActiveCycleKey] = useState<string | null>(null);
  const [seatDrafts, setSeatDrafts] = useState<Record<string, string>>({});
  const [purchasingPackageId, setPurchasingPackageId] = useState<string | null>(null);
  const [checkoutError, setCheckoutError] = useState<SdkworkTeamSubscriptionError | null>(null);

  useEffect(() => {
    let active = true;
    setIsLoading(true);
    setLoadError(null);
    setBenefitsByRank({});

    // Packages are the saleable rows; groups only name the billing options. A
    // membership deployment that does not serve groups yet must not fail the
    // whole surface, so the group read degrades to the recurrence fallback.
    void Promise.all([
      port.listPackages(),
      port.listPackageGroups().catch((): readonly SdkworkTeamPackageGroup[] => []),
    ])
      .then(([items, groups]) => {
        if (!active) {
          return;
        }
        setPackages(items);
        setPackageGroups(groups);
        const ranks = items
          .map((item) => Number(item.planRank))
          .filter((rank) => Number.isFinite(rank) && rank > 0);
        void loadSdkworkTeamPlanBenefitsByRank(ranks).then((benefits) => {
          if (active) {
            setBenefitsByRank(benefits);
          }
        });
      })
      .catch((error: unknown) => {
        if (active) {
          setLoadError(normalizeSdkworkTeamError(error));
        }
      })
      .finally(() => {
        if (active) {
          setIsLoading(false);
        }
      });

    return () => {
      active = false;
    };
  }, [port, reloadToken]);

  const plans = groupTeamPlanPackages(packages);
  const cycleOptions = buildTeamCycleOptions(
    packages,
    packageGroups,
    (cycle) => copy(CYCLE_COPY[cycle].key, CYCLE_COPY[cycle].fallback),
  );
  const activeOption = cycleOptions.find((option) => option.key === activeCycleKey)
    ?? cycleOptions.find((option) => (
      restorePackageId !== undefined
      && option.packages.some((pkg) => pkg.id === restorePackageId)
    ))
    ?? cycleOptions[0]
    ?? null;

  function resolveCyclePeriodLabel(option: SdkworkTeamCycleOption | null): string {
    const cycle = option?.billingCycle;
    if (cycle && CYCLE_PERIOD_COPY[cycle]) {
      return copy(CYCLE_PERIOD_COPY[cycle].key, CYCLE_PERIOD_COPY[cycle].fallback);
    }
    return copy("token_plan.team.per_period_month", "/ 月");
  }

  function resolveCyclePointsPeriodLabel(option: SdkworkTeamCycleOption | null): string {
    const cycle = option?.billingCycle;
    if (cycle && CYCLE_POINTS_PERIOD_COPY[cycle]) {
      return copy(CYCLE_POINTS_PERIOD_COPY[cycle].key, CYCLE_POINTS_PERIOD_COPY[cycle].fallback);
    }
    return copy("token_plan.team.points_period_month", "月");
  }

  function setSeatDraft(groupKey: string, value: string): void {
    setSeatDrafts((current) => ({ ...current, [groupKey]: value }));
  }

  function stepSeat(groupKey: string, nextSeats: number, bounds: SdkworkTeamSeatBounds): void {
    setSeatDraft(groupKey, String(clampTeamSeatCount(nextSeats, bounds)));
  }

  function handleBuy(request: SdkworkTeamBuyRequest, packageId: string): void {
    if (purchasingPackageId) {
      return;
    }
    setCheckoutError(null);
    setPurchasingPackageId(packageId);

    void onBuy(request)
      .catch((error: unknown) => {
        setCheckoutError(normalizeSdkworkTeamError(error));
      })
      .finally(() => {
        setPurchasingPackageId(null);
      });
  }

  const checkoutErrorCopy = checkoutError ? resolveTeamPlanErrorCopy(checkoutError.reason) : null;

  return (
    <section className="space-y-6" data-team-plan-cards>
      <div className="flex flex-col gap-4 sm:flex-row sm:items-end sm:justify-between">
        <div className="min-w-0">
          <h2 className="text-xl font-semibold tracking-tight text-slate-950 dark:text-white">
            {mode === "expand"
              ? copy("token_plan.team.buy_more_seats", "购买更多席位")
              : hasActiveSubscription
                ? copy("token_plan.team.plan_title", "续费或升级团队订阅")
                : copy("token_plan.team.title", "团队订阅")}
          </h2>
          <p className="mt-1 max-w-xl text-sm leading-6 text-slate-500 dark:text-slate-400">
            {copy("token_plan.team.subtitle", "一个组织、一张账单，席位分配给团队成员。")}
          </p>
        </div>

        <div className="flex shrink-0 items-center gap-2 self-start sm:self-auto">
          {onCancel ? (
            <Button onClick={onCancel} size="sm" type="button" variant="ghost">
              {copy("cancel", "取消")}
            </Button>
          ) : null}
          <div
            aria-label={copy("token_plan.team.period", "计费周期")}
            className="inline-flex max-w-full flex-nowrap gap-0.5 overflow-x-auto rounded-md border border-slate-200 bg-slate-100 p-0.5 dark:border-white/10 dark:bg-white/5"
            data-team-cycle-tabs
            role="group"
          >
            {cycleOptions.map((option) => {
              const isActive = option.key === activeOption?.key;
              return (
                <button
                  aria-pressed={isActive}
                  className={`inline-flex min-h-9 items-center gap-1 rounded-[0.3rem] px-4 text-sm font-semibold transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500 disabled:cursor-not-allowed disabled:opacity-40 ${
                    isActive
                      ? "bg-white text-slate-950 shadow-sm dark:bg-slate-800 dark:text-white"
                      : "text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white"
                  }`}
                  data-team-cycle-tab={option.key}
                  key={option.key}
                  onClick={() => { setActiveCycleKey(option.key) }}
                  type="button"
                >
                  <span className="whitespace-nowrap" data-team-cycle-tab-label>
                    {option.label}
                  </span>
                  {option.description ? (
                    <span className="whitespace-nowrap text-[0.75rem] font-bold opacity-70">
                      {" "}
                      {option.description}
                    </span>
                  ) : null}
                </button>
              );
            })}
          </div>
        </div>
      </div>

      {activeOption?.billingCycle && CYCLE_HINT_COPY[activeOption.billingCycle] ? (
        <p
          className="text-xs font-medium text-emerald-600 dark:text-emerald-400"
          data-team-cycle-hint={activeOption.billingCycle}
        >
          {copy(
            CYCLE_HINT_COPY[activeOption.billingCycle]!.key,
            CYCLE_HINT_COPY[activeOption.billingCycle]!.fallback,
          )}
        </p>
      ) : null}

      {checkoutError && checkoutErrorCopy ? (
        <StatusNotice
          title={copy("token_plan.team.checkout_failed", "团队订阅支付未能发起。")}
          tone="danger"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <span className="text-sm">
              {formatSdkworkTeamCopy(copy(checkoutErrorCopy.key, checkoutErrorCopy.fallback), {
                seats: String(initialSeats),
              })}
            </span>
            <Button
              onClick={() => { setCheckoutError(null) }}
              size="sm"
              type="button"
              variant="ghost"
            >
              {copy("close", "关闭")}
            </Button>
          </div>
        </StatusNotice>
      ) : null}

      {isLoading ? (
        <LoadingBlock label={copy("token_plan.team.loading", "正在加载团队订阅…")} />
      ) : null}

      {!isLoading && loadError ? (
        <StatusNotice title={copy("token_plan.team.load_failed", "团队订阅加载失败。")} tone="danger">
          <div className="flex flex-wrap items-center justify-end gap-2">
            <Button
              onClick={() => { setReloadToken((token) => token + 1) }}
              size="sm"
              type="button"
              variant="ghost"
            >
              {copy("token_plan.team.retry", "重试")}
            </Button>
          </div>
        </StatusNotice>
      ) : null}

      {!isLoading && !loadError && plans.length === 0 ? (
        <EmptyState description={copy("token_plan.team.empty_packages", "暂无团队订阅套餐。")} />
      ) : null}

      {!isLoading && !loadError && plans.length > 0 ? (
        <div
          className="sdkwork-team-plan-grid grid grid-cols-1 gap-6 md:grid-cols-4"
          data-team-plan-grid
          style={{
            // One row holds every plan up to four columns; a fifth plan wraps.
            "--sdkwork-team-plan-columns": String(Math.min(4, Math.max(1, plans.length))),
          } as CSSProperties}
        >
          {plans.map((group) => {
            const activePackage = selectTeamPlanPackage(group, activeOption);
            if (!activePackage) {
              return null;
            }
            const isExpanding = mode === "expand";
            const planBounds = resolveTeamSeatBounds(activePackage);
            // An existing subscription is renewed or upgraded as it is: the
            // backend keeps `seats_purchased` unchanged for both actions, so a
            // renewal/upgrade checkout must send exactly the current seat
            // count. Only `add_seats` changes the licensed pool.
            const isPlanChange = !isExpanding && hasActiveSubscription;
            // The target plan's `seat_min` is a new-purchase floor only: an
            // existing subscription continues at its current seat count, so a
            // lower current pool never blocks renewing or upgrading. Do not
            // clamp the locked count to the target minimum either: the backend
            // rejects a renewal/upgrade whose quantity differs from
            // seats_purchased.
            const lockedSeats = isPlanChange ? Math.max(1, Math.trunc(initialSeats)) : null;
            // Expanding an existing subscription sells ADDITIONAL seats: the
            // stepper floor is one seat and the default is five (or the plan
            // minimum), never the current seat total.
            const bounds = isExpanding
              ? resolveAdditionalSeatBounds(planBounds)
              : lockedSeats !== null
                ? { max: lockedSeats, min: lockedSeats }
                : planBounds;
            // Default from the effective bounds, not the target plan's bounds:
            // a renewal/upgrade is locked to the current seat total, so raising
            // the draft to the target minimum would show a seat count the
            // checkout cannot buy (and a spurious "up to N seats" warning).
            const draft = seatDrafts[group.planId]
              ?? String(
                isExpanding
                  ? resolveDefaultAdditionalSeatCount(planBounds)
                  : resolveDefaultTeamSeatCount(bounds, initialSeats),
              );
            const parsedSeats = parseTeamSeatInput(draft, bounds);
            const seats = clampTeamSeatCount(parsedSeats, bounds);
            const isDowngrade = isPlanChange
              && currentPlanRank !== undefined
              && currentPlanRank > 0
              && group.planRank < currentPlanRank;
            const action: SdkworkTeamCheckoutAction = isExpanding
              ? "add_seats"
              : isPlanChange
                ? (currentPlanRank !== undefined
                  && currentPlanRank > 0
                  && group.planRank > currentPlanRank
                  ? "upgrade"
                  : "renew")
                : "purchase";
            const planLocked = (isExpanding
              && currentPlanId !== undefined
              && group.planId !== currentPlanId)
              || isDowngrade;
            const draftOutOfBounds = !/^\d+$/.test(draft.trim()) || parsedSeats < bounds.min || parsedSeats > bounds.max;
            const total = computeTeamSeatTotal(activePackage.price, seats);
            const isPurchasing = purchasingPackageId === activePackage.id;
            const unitPrice = formatTeamCnyAmount(Number(activePackage.price));
            const originalPrice = activePackage.originalPrice
              ? formatTeamCnyAmount(Number(activePackage.originalPrice))
              : null;
            const periodLabel = resolveCyclePeriodLabel(activeOption);
            const pointsPeriodLabel = resolveCyclePointsPeriodLabel(activeOption);
            const seatPointsAmount = Number(activePackage.seatPointsAmount);
            const seatRangeLabel = formatSdkworkTeamCopy(
              copy("token_plan.team.seat_range", "{{min}}–{{max}} 个席位"),
              {
                max: String(planBounds.max),
                min: String(planBounds.min),
              },
            );
            const pointsLabel = seatPointsAmount > 0
              ? formatSdkworkTeamCopy(
                copy("token_plan.team.points_included", "每席位 {{points}} 会员积分/{{period}}"),
                {
                  period: pointsPeriodLabel,
                  points: seatPointsAmount.toLocaleString("en-US"),
                },
              )
              : seatRangeLabel;
            const planDescription = activePackage.description?.trim()
              || copy("token_plan.team.plan_subtitle", "按席位计费，可分配给团队成员");
            const benefits = benefitsByRank[group.planRank] ?? [];
            const features = benefits.length > 0
              ? teamBenefitFeatures(benefits)
              : fallbackTeamFeatures(copy);
            const planChangeNote = isDowngrade
              ? copy(
                "token_plan.team.downgrade_hint",
                "不能降级到更低档位；请选择更高档位升级，或续费当前套餐。",
              )
              : isExpanding
                ? planLocked
                  ? copy(
                    "token_plan.team.expand_plan_locked",
                    "扩容仅支持当前订阅套餐；其他套餐请先升级订阅。",
                  )
                  : copy(
                    "token_plan.team.add_seats_hint",
                    "新增席位立即生效，按当前订阅周期内的席位单价计费；订阅周期保持不变。",
                  )
                : hasActiveSubscription && action === "upgrade"
                  ? copy(
                    "token_plan.team.upgrade_hint",
                    "升级到所选套餐档位，已购席位数保持不变。",
                  )
                  : hasActiveSubscription && action === "renew"
                    ? copy(
                      "token_plan.team.renew_hint",
                      "在当前订阅基础上续期，已购席位数保持不变。",
                    )
                    : null;
            const showPlanChangeNote = isExpanding || hasActiveSubscription;

            const seatControls = (
              <div className="space-y-2" data-team-seat-controls>
                <div className="flex h-5 items-center justify-between gap-2">
                  <label
                    className="text-[13px] font-medium text-zinc-700 dark:text-zinc-300"
                    htmlFor={`team-seat-input-${group.planId}`}
                  >
                    {isExpanding
                      ? copy("token_plan.team.seat_label_add", "增加的席位数")
                      : copy("token_plan.team.seat_label", "席位数")}
                  </label>
                  <span className="inline-flex items-center gap-1 text-[12px] text-zinc-500 dark:text-zinc-400">
                    <UsersRound aria-hidden="true" className="h-3.5 w-3.5" />
                    {copy("token_plan.team.seat_unit", "个席位")}
                  </span>
                </div>

                <div className="flex items-stretch gap-2">
                  <button
                    aria-label={`${copy("token_plan.team.seat_label", "席位数")} −`}
                    className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-zinc-200 text-zinc-600 transition-colors hover:bg-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500 disabled:cursor-not-allowed disabled:opacity-40 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                    disabled={seats <= bounds.min || isPurchasing || planLocked}
                    onClick={() => { stepSeat(group.planId, seats - 1, bounds) }}
                    type="button"
                  >
                    <Minus aria-hidden="true" className="h-4 w-4" />
                  </button>
                  <input
                    aria-describedby={`team-seat-hint-${group.planId}`}
                    className="h-9 w-full min-w-0 rounded-full border border-zinc-200 bg-white px-3 text-center text-sm font-semibold tabular-nums text-zinc-950 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500 disabled:cursor-not-allowed disabled:opacity-60 dark:border-zinc-700 dark:bg-zinc-950 dark:text-white"
                    id={`team-seat-input-${group.planId}`}
                    disabled={planLocked}
                    inputMode="numeric"
                    onBlur={() => { setSeatDraft(group.planId, String(seats)) }}
                    onChange={(event) => {
                      setSeatDraft(
                        group.planId,
                        event.target.value.replaceAll(/[^0-9]/g, "").slice(0, 5),
                      );
                    }}
                    pattern="[0-9]*"
                    type="text"
                    value={draft}
                  />
                  <button
                    aria-label={`${copy("token_plan.team.seat_label", "席位数")} +`}
                    className="inline-flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-zinc-200 text-zinc-600 transition-colors hover:bg-zinc-100 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500 disabled:cursor-not-allowed disabled:opacity-40 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                    disabled={seats >= bounds.max || isPurchasing || planLocked}
                    onClick={() => { stepSeat(group.planId, seats + 1, bounds) }}
                    type="button"
                  >
                    <Plus aria-hidden="true" className="h-4 w-4" />
                  </button>
                </div>

                <p
                  className="h-4 text-xs text-amber-600 dark:text-amber-400"
                  id={`team-seat-hint-${group.planId}`}
                  role="status"
                >
                  {isDowngrade
                    ? copy(
                      "token_plan.team.downgrade_hint",
                      "不能降级到更低档位；请选择更高档位升级，或续费当前套餐。",
                    )
                    : parsedSeats < bounds.min
                      ? formatSdkworkTeamCopy(
                        copy("token_plan.team.seat_min_hint", "该套餐至少购买 {{min}} 个席位。"),
                        { min: String(bounds.min) },
                      )
                      : null}
                  {parsedSeats > bounds.max
                    ? formatSdkworkTeamCopy(
                      copy("token_plan.team.seat_max_hint", "最多 {{max}} 个席位。"),
                      { max: String(bounds.max) },
                    )
                    : null}
                </p>

                <div className="flex h-10 items-center justify-between gap-2 border-t border-dashed border-zinc-200 pt-2 dark:border-zinc-800">
                  <span className="text-[13px] text-zinc-500 dark:text-zinc-400">
                    {copy("token_plan.team.total", "合计")}
                  </span>
                  <span className="text-lg font-semibold tabular-nums text-zinc-950 dark:text-white">
                    {formatTeamCnyAmount(total)}
                  </span>
                </div>

                {showPlanChangeNote ? (
                  <p
                    className="line-clamp-2 h-10 text-xs leading-5 text-zinc-500 dark:text-zinc-400"
                    data-team-plan-change-hint
                  >
                    {planChangeNote ?? ""}
                  </p>
                ) : null}
              </div>
            );

            return (
              <SdkworkSubscriptionCatalogPlanCard
                actionDisabled={isPurchasing || planLocked || draftOutOfBounds}
                actionLabel={!isSignedIn
                  ? copy("token_plan.team.sign_in_to_subscribe", "登录后订阅")
                  : isExpanding
                    ? formatSdkworkTeamCopy(
                      copy("token_plan.team.add_seats", "增加 {{seats}} 个席位"),
                      { seats: String(seats) },
                    )
                    : action === "upgrade"
                      ? formatSdkworkTeamCopy(
                        copy("token_plan.team.upgrade_plan", "升级到 {{plan}}"),
                        { plan: group.planName },
                      )
                      : action === "renew"
                        ? formatSdkworkTeamCopy(
                          copy("token_plan.team.renew_seats", "续费 {{seats}} 个席位"),
                          { seats: String(seats) },
                        )
                        : formatSdkworkTeamCopy(
                          copy("token_plan.team.buy_seats", "订阅 {{seats}} 个席位"),
                          { seats: String(seats) },
                        )}
                actionLoading={isPurchasing}
                dataAttributes={{ "data-team-plan-card": group.planId }}
                description={planDescription}
                extra={seatControls}
                features={features}
                highlightLabel={pointsLabel}
                highlightSecondary={seatRangeLabel}
                key={group.planId}
                name={group.planName}
                onAction={() => {
                  handleBuy({
                    mode,
                    action,
                    packageId: activePackage.id,
                    packageName: activePackage.name,
                    periodLabel: `${formatSdkworkTeamCopy(
                      copy("token_plan.team.checkout_seats", "{{seats}} 个席位"),
                      { seats: String(seats) },
                    )} · ${periodLabel}`,
                    seats,
                    total,
                    ...(activePackage.originalPrice
                      ? {
                        originalPriceLabel: formatTeamCnyAmount(
                          Number(activePackage.originalPrice) * seats,
                        ),
                      }
                      : {}),
                  }, activePackage.id);
                }}
                originalPriceLabel={originalPrice ?? undefined}
                periodLabel={`${copy("token_plan.team.per_seat", "/ 席位")}${periodLabel}`}
                priceLabel={unitPrice}
                recommended={group.recommended}
                recommendedLabel={copy("token_plan.team.recommended", "推荐")}
                tone="sky"
              />
            );
          })}
        </div>
      ) : null}
    </section>
  );
}
