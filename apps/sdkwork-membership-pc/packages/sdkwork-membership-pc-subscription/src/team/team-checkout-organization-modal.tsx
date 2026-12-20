import { useEffect, useState } from "react";
import { Building2, Check, ChevronDown, Loader2, Plus, ShieldAlert } from "lucide-react";

import type {
  SdkworkTeamMembershipKind,
  SdkworkTeamOrganizationChoice,
} from "./team-subscription-port";
import { useSdkworkTeamTranslate } from "./team-surface-context";

/** Result of the confirmation step: what the buyer chose, or that they cancelled. */
export type SdkworkTeamCheckoutOrganizationDecision =
  | { readonly kind: "selected"; readonly organizationId: string }
  | { readonly kind: "cancel" };

export interface SdkworkTeamCheckoutOrganizationModalProps {
  /** Organizations the buyer may bill this purchase to. */
  organizations: readonly SdkworkTeamOrganizationChoice[];
  /** What the buyer is confirming, e.g. "团队专业版 · 5 个席位". */
  planSummary: string;
  /** Total amount shown before the order is created. */
  amountLabel: string;
  /** Whether a request is in flight (order creation or organization switch). */
  isBusy: boolean;
  /** Failure of the last attempt, when any. */
  errorMessage?: string;
  /** Whether the organizations list itself failed to load. */
  organizationsUnavailable?: boolean;
  /** Whether the caller may certify a new company for this purchase. */
  canStartEnterpriseCertification?: boolean;
  /**
   * Whether the last failure needs a fresh sign-in.
   *
   * Some platforms bind the organization scope to the login challenge, so
   * switching mid-session answers 400. The step then offers sign-in next to the
   * reason instead of leaving the buyer with a dead message.
   */
  requiresSignIn?: boolean;
  onSignIn?: () => void;
  onConfirm: (decision: SdkworkTeamCheckoutOrganizationDecision) => void;
  onRetryOrganizations?: () => void;
  /**
   * Opens the enterprise certification flow.
   *
   * Offered only when the account administers no organization at all, because a
   * buyer who already belongs to one does not need a second company to check
   * out.
   */
  onStartEnterpriseCertification?: () => void;
}

const ROLE_COPY: Record<SdkworkTeamMembershipKind, { fallback: string; key: string }> = {
  admin: { fallback: "管理员", key: "token_plan.team.role_admin" },
  member: { fallback: "成员", key: "token_plan.team.role_member" },
  owner: { fallback: "所有者", key: "token_plan.team.role_owner" },
};

/**
 * The confirmation step of a team purchase.
 *
 * Industry practice, and the rule this component implements: an organization
 * is never a page-level filter — it is a property of the order. A buyer sees one
 * price, taps buy, and confirms who pays. The confirmation step exists for two
 * reasons only:
 *
 * 1. **Several organizations** — the buyer must say which organization is
 *    billed. Picking here (with the current session organization preselected)
 *    costs one tap and keeps the page free of an organization switcher.
 * 2. **No organization** — billing requires one, so the step explains that and
 *    routes into enterprise certification instead of dead-ending.
 *
 * A buyer with exactly one organization never sees a choice: the container skips
 * this modal and goes straight to payment.
 */
export function SdkworkTeamCheckoutOrganizationModal({
  amountLabel,
  canStartEnterpriseCertification = true,
  errorMessage,
  isBusy,
  onConfirm,
  onRetryOrganizations,
  onSignIn,
  onStartEnterpriseCertification,
  organizations,
  organizationsUnavailable = false,
  planSummary,
  requiresSignIn = false,
}: SdkworkTeamCheckoutOrganizationModalProps) {
  const copy = useSdkworkTeamTranslate();
  const hasOrganizations = organizations.length > 0;
  // Selection is local until the buyer presses the pay button: tapping a
  // row must never commit the purchase (billing org + session switch) —
  // a misclick on the wrong row would otherwise bill the wrong enterprise.
  const [pickedId, setPickedId] = useState<string | null>(null);
  const selected = organizations.find((organization) => organization.organizationId === pickedId)
    ?? organizations.find((organization) => organization.isCurrent)
    ?? organizations[0];

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === "Escape" && !isBusy) {
        onConfirm({ kind: "cancel" });
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [isBusy, onConfirm]);

  return (
    <div
      aria-modal="true"
      className="fixed inset-0 z-50 flex items-end justify-center bg-black/50 p-0 sm:items-center sm:p-6"
      data-team-organization-confirmation
      data-team-organization-count={organizations.length}
      onClick={(event) => {
        if (event.target === event.currentTarget && !isBusy) {
          onConfirm({ kind: "cancel" });
        }
      }}
      role="dialog"
    >
      <div className="w-full max-w-lg overflow-hidden rounded-t-2xl bg-white shadow-xl sm:rounded-2xl dark:bg-zinc-950">
        <div className="border-b border-slate-100 px-5 py-4 dark:border-white/5">
          <h2 className="text-base font-semibold text-slate-950 dark:text-white">
            {copy(
              "token_plan.team.confirm_title",
              hasOrganizations ? "确认购买组织" : "购买组织版需要先完成企业认证",
            )}
          </h2>
          <p className="mt-1 text-sm leading-6 text-slate-500 dark:text-slate-400">
            {copy(
              "token_plan.team.confirm_hint",
              hasOrganizations
                ? "组织版套餐按组织计费，请确认由哪个组织支付。"
                : "组织版套餐按公司计费。完成企业认证后即可创建企业组织并购买。",
            )}
          </p>
        </div>

        <div className="space-y-3 px-5 py-4">
          <div className="rounded-xl border border-slate-200 px-4 py-3 dark:border-white/10">
            <p className="text-sm font-medium text-slate-900 dark:text-white">{planSummary}</p>
            <p className="mt-1 text-lg font-semibold text-slate-950 dark:text-white">{amountLabel}</p>
          </div>

          {hasOrganizations ? (
            <div className="space-y-2">
              <p className="text-xs font-medium text-slate-500 dark:text-slate-400">
                {copy("token_plan.team.confirm_billed_to", "付款组织")}
              </p>
              <ul className="max-h-64 space-y-1.5 overflow-y-auto" role="list">
                {organizations.map((organization) => {
                  const roleCopy = organization.role ? ROLE_COPY[organization.role] : null;
                  const isSelected = organization.organizationId === selected?.organizationId;
                  return (
                    <li key={organization.organizationId}>
                      <button
                        aria-pressed={isSelected}
                        className={`flex w-full items-center gap-3 rounded-lg border px-3 py-2.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-sky-500 ${
                          isSelected
                            ? "border-sky-500 bg-sky-500/[0.06]"
                            : "border-slate-200 hover:bg-slate-50 dark:border-white/10 dark:hover:bg-white/5"
                        }`}
                        data-team-organization-selected={isSelected ? "true" : undefined}
                        data-team-organization-option={organization.organizationId}
                        disabled={isBusy}
                        onClick={() => {
                          setPickedId(organization.organizationId);
                        }}
                        type="button"
                      >
                        <span className="inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-slate-100 text-slate-500 dark:bg-white/10 dark:text-slate-300">
                          <Building2 aria-hidden="true" className="h-4 w-4" />
                        </span>
                        <span className="min-w-0 flex-1">
                          <span className="block truncate text-sm font-semibold text-slate-950 dark:text-white">
                            {organization.organizationName?.trim() || organization.organizationId}
                          </span>
                          {roleCopy ? (
                            <span className="mt-0.5 block text-xs text-slate-500 dark:text-slate-400">
                              {copy(roleCopy.key, roleCopy.fallback)}
                            </span>
                          ) : null}
                        </span>
                        {isSelected ? (
                          <Check aria-hidden="true" className="h-4 w-4 shrink-0 text-sky-600" />
                        ) : null}
                      </button>
                    </li>
                  );
                })}
              </ul>
            </div>
          ) : null}

          {organizationsUnavailable ? (
            <div className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-800 dark:border-amber-500/30 dark:bg-amber-500/10 dark:text-amber-300">
              <ShieldAlert aria-hidden="true" className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span className="flex-1">
                {copy(
                  "token_plan.team.confirm_organizations_unavailable",
                  "暂时无法读取你所属的组织，请重试。",
                )}
              </span>
              {onRetryOrganizations ? (
                <button
                  className="shrink-0 font-medium underline"
                  onClick={onRetryOrganizations}
                  type="button"
                >
                  {copy("token_plan.team.retry", "重试")}
                </button>
              ) : null}
            </div>
          ) : null}

          {errorMessage ? (
            <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-red-200 bg-red-50 px-3 py-2 text-xs text-red-700 dark:border-red-500/30 dark:bg-red-500/10 dark:text-red-300" role="alert">
              <span className="flex-1">{errorMessage}</span>
              {requiresSignIn && onSignIn ? (
                <button
                  className="shrink-0 rounded-md bg-red-600 px-3 py-1.5 font-medium text-white hover:bg-red-700"
                  onClick={onSignIn}
                  type="button"
                >
                  {copy("nav.signin", "登录")}
                </button>
              ) : null}
            </div>
          ) : null}

          {!hasOrganizations && !organizationsUnavailable && canStartEnterpriseCertification && onStartEnterpriseCertification ? (
            <button
              className="flex w-full items-center justify-between gap-2 rounded-lg border border-slate-300 px-4 py-3 text-left text-sm font-medium text-slate-800 transition-colors hover:bg-slate-50 disabled:opacity-60 dark:border-white/15 dark:text-slate-100 dark:hover:bg-white/5"
              disabled={isBusy}
              onClick={onStartEnterpriseCertification}
              type="button"
            >
              <span className="flex items-center gap-2">
                <Plus aria-hidden="true" className="h-4 w-4" />
                {copy("token_plan.team.confirm_certify", "立即完成企业认证")}
              </span>
              <ChevronDown aria-hidden="true" className="h-4 w-4 rotate-[-90deg] text-slate-400" />
            </button>
          ) : null}
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-slate-100 px-5 py-3 dark:border-white/5">
          <button
            className="text-sm font-medium text-slate-600 hover:text-slate-900 dark:text-slate-300 dark:hover:text-white"
            disabled={isBusy}
            onClick={() => { onConfirm({ kind: "cancel" }); }}
            type="button"
          >
            {copy("token_plan.team.confirm_cancel", "取消")}
          </button>
          {hasOrganizations ? (
            <button
              className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-4 py-2 text-sm font-medium text-white hover:bg-sky-700 disabled:opacity-60"
              disabled={isBusy || selected === undefined}
              onClick={() => {
                if (selected) {
                  onConfirm({ kind: "selected", organizationId: selected.organizationId });
                }
              }}
              type="button"
            >
              {isBusy ? <Loader2 aria-hidden="true" className="h-4 w-4 animate-spin" /> : null}
              {copy("token_plan.team.confirm_pay", "去支付")}
            </button>
          ) : null}
        </div>
      </div>
    </div>
  );
}
