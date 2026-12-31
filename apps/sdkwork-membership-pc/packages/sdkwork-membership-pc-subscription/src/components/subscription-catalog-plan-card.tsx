import type { ReactNode } from "react";
import { Check, Loader2, Minus, Sparkles } from "lucide-react";

/**
 * Accent palette shared by the audience plan cards. The layout is identical
 * across audiences; only the accent color differs.
 */
export type SdkworkSubscriptionCatalogPlanCardTone = "orange" | "sky" | "amber" | "brand";

export interface SdkworkSubscriptionCatalogPlanCardFeature {
  text: string;
  tag?: string;
  /** False renders an exclusion marker instead of a check. */
  included?: boolean;
  /** Keep the check slot but hide the icon, matching the personal comparison rows. */
  emptyCheck?: boolean;
}

export interface SdkworkSubscriptionCatalogPlanCardProps {
  /** Stable data attributes placed on the article (for audience selectors). */
  dataAttributes?: Record<string, string | undefined>;
  name: string;
  description?: string;
  priceLabel: string;
  pricePrefix?: string;
  originalPriceLabel?: string;
  periodLabel?: string;
  recommended?: boolean;
  recommendedLabel?: string;
  tone: SdkworkSubscriptionCatalogPlanCardTone;
  highlightLabel: string;
  highlightSecondary?: string;
  /** Optional audience-specific controls (for example the team seat stepper). */
  extra?: ReactNode;
  actionLabel: string;
  actionDisabled?: boolean;
  actionLoading?: boolean;
  onAction: () => void;
  features: readonly SdkworkSubscriptionCatalogPlanCardFeature[];
  tags?: readonly string[];
}

const TONE_CLASSES: Record<
  SdkworkSubscriptionCatalogPlanCardTone,
  {
    badge: string;
    check: string;
    icon: string;
    recommendedCard: string;
  }
> = {
  amber: {
    badge: "bg-amber-100 text-amber-700 dark:bg-amber-500/15 dark:text-amber-300",
    check: "text-amber-500",
    icon: "text-amber-500",
    recommendedCard: "border-amber-300/70 dark:border-amber-500/30",
  },
  brand: {
    badge:
      "bg-[color-mix(in_srgb,var(--sdk-color-brand-primary)_14%,transparent)] text-[var(--sdk-color-brand-primary)]",
    check: "text-[var(--sdk-color-brand-primary)]",
    icon: "text-[var(--sdk-color-brand-primary)]",
    recommendedCard:
      "border-[color-mix(in_srgb,var(--sdk-color-brand-primary)_45%,transparent)]",
  },
  orange: {
    badge: "bg-orange-50 text-orange-600 dark:bg-orange-500/10 dark:text-orange-300",
    check: "text-zinc-400 dark:text-zinc-500",
    icon: "text-orange-500",
    recommendedCard: "border-orange-300/70 dark:border-orange-500/30",
  },
  sky: {
    badge: "bg-sky-500/10 text-sky-600 dark:text-sky-400",
    check: "text-sky-500",
    icon: "text-sky-500",
    recommendedCard: "border-sky-400/60 dark:border-sky-500/30",
  },
};

/**
 * Split a formatted currency label into its symbol and amount so every
 * audience renders the same compact currency prefix beside the large amount.
 * @param label - formatted price label such as `¥1,083`.
 * @param fallbackPrefix - currency prefix used when the label carries none.
 * @returns the prefix and numeric amount without duplicating the symbol.
 */
function splitPriceLabel(
  label: string,
  fallbackPrefix: string | undefined,
): { prefix: string | undefined; amount: string } {
  const trimmed = label.trim();
  const match = /^([¥$€£])(.*)$/u.exec(trimmed);
  if (match) {
    return { prefix: match[1], amount: match[2] ?? "" };
  }
  return { prefix: fallbackPrefix, amount: trimmed };
}

/**
 * Shared plan card used by the personal, team, angel and private-board
 * catalogs. Fixed-height blocks above the purchase button keep the action on
 * one horizontal line across every card in a row, while the benefit list
 * starts below the action like the personal catalog.
 *
 * @param props - card content, theme tone, optional controls and action.
 * @returns one subscription plan card.
 */
export function SdkworkSubscriptionCatalogPlanCard({
  actionDisabled = false,
  actionLabel,
  actionLoading = false,
  dataAttributes,
  description,
  extra,
  features,
  highlightLabel,
  highlightSecondary,
  name,
  onAction,
  originalPriceLabel,
  periodLabel,
  priceLabel,
  pricePrefix,
  recommended = false,
  recommendedLabel,
  tags,
  tone,
}: SdkworkSubscriptionCatalogPlanCardProps) {
  const palette = TONE_CLASSES[tone];
  const price = splitPriceLabel(priceLabel, pricePrefix);
  const disabled = actionDisabled || actionLoading;

  return (
    <article
      className={`flex min-w-0 flex-col rounded-3xl border bg-white p-6 shadow-sm dark:bg-zinc-900 ${
        recommended
          ? palette.recommendedCard
          : "border-zinc-200 dark:border-zinc-800"
      }`}
      data-plan-card
      {...dataAttributes}
    >
      <div className="flex h-7 items-start justify-between gap-2">
        <h3
          className="min-w-0 truncate text-[20px] font-bold leading-7 text-zinc-900 dark:text-white"
          title={name}
        >
          {name}
        </h3>
        {recommended && recommendedLabel ? (
          <span
            className={`mt-0.5 shrink-0 whitespace-nowrap rounded-full px-2 py-0.5 text-[11px] font-semibold ${palette.badge}`}
          >
            {recommendedLabel}
          </span>
        ) : null}
      </div>

      <div className="mb-2 mt-3 flex h-11 items-baseline whitespace-nowrap">
        <span
          className={`text-[40px] font-black leading-none text-zinc-900 dark:text-white ${
            price.prefix ? "first-letter:text-[16px] first-letter:font-medium" : ""
          }`}
        >
          {price.prefix ?? ""}
          {price.amount}
        </span>
        {periodLabel || originalPriceLabel ? (
          <span className="ml-2 text-[14px] font-medium text-zinc-500 dark:text-zinc-400">
            {periodLabel}
            {originalPriceLabel ? (
              <span className="ml-1 line-through">{originalPriceLabel}</span>
            ) : null}
          </span>
        ) : null}
      </div>

      <p
        className="line-clamp-2 h-10 text-[12px] font-medium leading-5 text-zinc-500 dark:text-zinc-400"
        title={description || undefined}
      >
        {description ?? ""}
      </p>

      <div className="mb-6 mt-4 flex h-[84px] flex-col justify-center rounded-2xl border border-zinc-100 bg-zinc-50 p-4 dark:border-zinc-800/50 dark:bg-zinc-950">
        <div className="flex items-center gap-1.5 text-[14px] leading-5 font-bold text-zinc-900 dark:text-white">
          <Sparkles aria-hidden="true" className={`shrink-0 ${palette.icon}`} size={14} />
          <span className="min-w-0 truncate" title={highlightLabel}>
            {highlightLabel}
          </span>
        </div>
        <div
          className="mt-1.5 min-h-[18px] truncate text-[12px] leading-[18px] font-medium text-zinc-500 dark:text-zinc-400"
          title={highlightSecondary || undefined}
        >
          {highlightSecondary ?? ""}
        </div>
      </div>

      {extra ? <div className="mb-4">{extra}</div> : null}

      <button
        className={`mb-8 flex h-[50px] w-full shrink-0 items-center justify-center gap-2 rounded-full px-4 text-[15px] font-bold shadow-sm transition-all ${
          disabled
            ? "cursor-not-allowed bg-zinc-100 text-zinc-400 dark:bg-zinc-800 dark:text-zinc-500"
            : "bg-zinc-900 text-white hover:bg-zinc-800 dark:bg-white dark:text-zinc-900 dark:hover:bg-zinc-100"
        }`}
        data-plan-action
        disabled={disabled}
        onClick={onAction}
        type="button"
      >
        {actionLoading ? <Loader2 aria-hidden="true" className="h-4 w-4 animate-spin" /> : null}
        {actionLabel}
      </button>

      <div className="flex-1 space-y-4" data-plan-features>
        {features.map((feature, index) => (
          <div
            className="flex items-center justify-between gap-3"
            key={`${feature.text}-${String(index)}`}
          >
            <div className="flex min-w-0 items-center gap-3">
              {feature.emptyCheck ? (
                <Check aria-hidden="true" className="shrink-0 text-transparent" size={14} />
              ) : feature.included === false ? (
                <Minus
                  aria-hidden="true"
                  className="shrink-0 text-zinc-300 dark:text-zinc-600"
                  size={14}
                />
              ) : (
                <Check aria-hidden="true" className={`shrink-0 ${palette.check}`} size={14} />
              )}
              <span
                className="min-w-0 truncate text-[13px] font-medium text-zinc-700 dark:text-zinc-300"
                title={feature.text}
              >
                {feature.text}
              </span>
            </div>
            {feature.tag ? (
              <span className="shrink-0 whitespace-nowrap rounded border border-zinc-200 bg-zinc-100 px-2 py-0.5 text-[11px] font-bold text-zinc-600 dark:border-zinc-700 dark:bg-zinc-800 dark:text-zinc-400">
                {feature.tag}
              </span>
            ) : null}
          </div>
        ))}
      </div>

      {tags && tags.length > 0 ? (
        <div className="mt-4 flex flex-wrap gap-1.5">
          {tags.slice(0, 3).map((tag) => (
            <span
              className="rounded-full border border-zinc-200 px-2 py-0.5 text-xs text-zinc-500 dark:border-zinc-700 dark:text-zinc-400"
              key={tag}
            >
              {tag}
            </span>
          ))}
        </div>
      ) : null}
    </article>
  );
}
