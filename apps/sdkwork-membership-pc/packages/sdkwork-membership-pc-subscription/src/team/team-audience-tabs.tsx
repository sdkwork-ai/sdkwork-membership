import { Award, Building2, UserRound, UsersRound } from "lucide-react";

/** Which subscription audience the catalog page presents. */
export type SdkworkSubscriptionAudience = "personal" | "team" | "angel" | "board";

/** Optional copy overrides for the audience switch. */
export interface SdkworkSubscriptionAudienceLabels {
  /** Accessible group label. */
  label?: string;
  /** Personal tab label. */
  personal?: string;
  /** Team tab label. */
  team?: string;
  /** Angel tab label. */
  angel?: string;
  /** Private board tab label. */
  board?: string;
}

export interface SdkworkSubscriptionAudienceTabsProps {
  active: SdkworkSubscriptionAudience;
  labels?: SdkworkSubscriptionAudienceLabels;
  onChange: (audience: SdkworkSubscriptionAudience) => void;
  /** Localized lookup: key plus default copy. */
  translate: (key: string, defaultValue: string) => string;
  /**
   * Audiences to render, in order. The page derives this from the capabilities
   * it was given: a page without a team port keeps one personal tab, and the
   * angel tab only appears when the tenant's angel program is enabled.
   */
  audiences?: readonly SdkworkSubscriptionAudience[];
}

const DEFAULT_AUDIENCES: readonly SdkworkSubscriptionAudience[] = ["personal", "team"];

const AUDIENCE_ICONS = {
  angel: Award,
  board: UsersRound,
  personal: UserRound,
  team: Building2,
} as const;

/**
 * Top-level audience switch for the subscription catalog page.
 *
 * Layout is intrinsic: the strip is an `inline-flex` row with one gap unit
 * between tabs, and each tab keeps its icon and label on a single line
 * (`shrink-0` + `whitespace-nowrap`). Nothing stretches the strip across the
 * viewport, so three labels still fit on a narrow dark shell.
 *
 * @param props - active audience, copy overrides, change handler, lookup, and
 * the audiences to render.
 * @returns the audience tab strip.
 */
export function SdkworkSubscriptionAudienceTabs({
  active,
  audiences = DEFAULT_AUDIENCES,
  labels,
  onChange,
  translate,
}: SdkworkSubscriptionAudienceTabsProps) {
  return (
    <div className="flex w-full min-w-0 justify-center">
      <div
        aria-label={labels?.label ?? translate("token_plan.audience.label", "订阅类型")}
          className="inline-flex max-w-full flex-nowrap items-center justify-center gap-2 overflow-x-auto rounded-full border border-slate-200 bg-slate-100 p-1 dark:border-white/10 dark:bg-white/5"
        data-token-plan-audience-tabs
        role="tablist"
      >
        {audiences.map((audience) => {
          const isActive = audience === active;
          const Icon = AUDIENCE_ICONS[audience];
          const label = audience === "personal"
            ? labels?.personal ?? translate("token_plan.audience.personal", "个人订阅")
            : audience === "team"
              ? labels?.team ?? translate("token_plan.audience.team", "团队订阅")
              : audience === "angel"
                ? labels?.angel ?? translate("token_plan.audience.angel", "天使会员")
                : labels?.board ?? translate("token_plan.audience.board", "私董会会员");
          return (
            <button
              aria-selected={isActive}
              className={`inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap rounded-full px-4 py-2 text-sm font-semibold transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500 focus-visible:ring-offset-2 dark:focus-visible:ring-offset-black ${
                isActive
                  ? "bg-white text-slate-900 shadow-sm dark:bg-slate-800 dark:text-white"
                  : "text-slate-500 hover:text-slate-900 dark:text-slate-400 dark:hover:text-white"
              }`}
              data-audience={audience}
              key={audience}
              onClick={() => { onChange(audience) }}
              role="tab"
              type="button"
            >
              <Icon aria-hidden="true" className="h-4 w-4 shrink-0" />
              <span>{label}</span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
