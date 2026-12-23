import { useCallback, useEffect, useRef, useState } from "react";
import { ArrowLeft, Building2, LogIn, RefreshCw, ShieldCheck } from "lucide-react";
import { Button, LoadingBlock, StatusNotice } from "@sdkwork/ui-pc-react";

import type {
  SdkworkSubscriptionCatalogCheckoutPayment,
  SdkworkSubscriptionCatalogCheckoutPlan,
} from "../subscription-catalog-host";
import type { SdkworkSubscriptionPurchaseResult } from "../subscription-service";
import {
  SdkworkTeamCheckoutOrganizationModal,
  type SdkworkTeamCheckoutOrganizationDecision,
} from "./team-checkout-organization-modal";
import { SdkworkTeamOrganizationBindPanel } from "./team-organization-bind-panel";
import { SdkworkTeamPlanCards, type SdkworkTeamBuyRequest } from "./team-plan-cards";
import { resolveTeamPlanErrorCopy } from "./team-plan-error-copy";
import { formatTeamCnyAmount } from "./team-plan-pricing";
import { applyOverviewToComposition, teamOrganizationRoleLabelKey } from "./team-roster-composition";
import { SdkworkTeamSeatDirectory } from "./team-seat-directory";
import { SdkworkTeamSeatPolicyPanel } from "./team-seat-policy";
import { SdkworkTeamSubscriptionSummary } from "./team-subscription-summary";
import {
  isSdkworkTeamSubscriptionUnbound,
  loadSdkworkTeamSnapshot,
  normalizeSdkworkTeamError,
  resolveTeamOrganizationChoices,
  type SdkworkTeamCheckoutPayment,
  type SdkworkTeamErrorReason,
  type SdkworkTeamOwnMembership,
  type SdkworkTeamOrganizationChoice,
  type SdkworkTeamSnapshot,
  type SdkworkTeamSubscriptionError,
  type SdkworkTeamSubscriptionOverview,
} from "./team-subscription-port";
import {
  useSdkworkTeamIncludeSeatRoster,
  useSdkworkTeamSeatPermissions,
  useSdkworkTeamSurfaceRuntime,
  useSdkworkTeamTranslate,
} from "./team-surface-context";

/**
 * Organization (team) subscription container.
 *
 * Data access is centralized in the host port (`SdkworkTeamSubscriptionPort`),
 * which is the only module that resolves membership, IAM, and order SDK clients.
 * Membership returns membership-owned facts only (the subscription overview and
 * the seat assignments); the organization roster, the caller's role, and the
 * member counts are composed from the IAM roster through that same port.
 *
 * This component owns the snapshot request lifecycle (bootstrap, retry,
 * unauthenticated sign-in guidance), the in-page organization switch, the
 * seat-management composition, and the hand-off to the host checkout dialog, so
 * both hosts render one team surface.
 */

interface TeamPlanState {
  isBootstrapped: boolean;
  isLoading: boolean;
  lastError: SdkworkTeamSubscriptionError | null;
  ownMemberships: readonly SdkworkTeamOwnMembership[];
  ownMembershipsFailed: boolean;
  snapshot: SdkworkTeamSnapshot | null;
}

const INITIAL_TEAM_PLAN_STATE: TeamPlanState = {
  isBootstrapped: false,
  isLoading: false,
  lastError: null,
  ownMemberships: [],
  ownMembershipsFailed: false,
  snapshot: null,
};

const ROLE_COPY: Record<string, { fallback: string; key: string }> = {
  admin: { fallback: "管理员", key: "token_plan.team.role_admin" },
  member: { fallback: "成员", key: "token_plan.team.role_member" },
  owner: { fallback: "所有者", key: "token_plan.team.role_owner" },
};

/** Display names resolved for at most this many organizations (selector list). */
const ORGANIZATION_NAME_LIMIT = 5;

interface PendingTeamCheckout {
  mode: SdkworkTeamBuyRequest["mode"];
  action: SdkworkTeamBuyRequest["action"];
  payment: SdkworkTeamCheckoutPayment;
  plan: SdkworkSubscriptionCatalogCheckoutPlan;
}

/**
 * A purchase the buyer started, held until the billing organization is known.
 *
 * The organization is a property of the order, not of the page: the plan cards
 * are the same for everyone, and the buyer is asked who pays only at the moment
 * the order would be created. That keeps the pricing surface identical for a
 * personal and an organizational buyer, and it means the answer is committed
 * together with the order instead of drifting from a session-level switch.
 */
interface PendingOrganizationConfirmation {
  readonly request: SdkworkTeamBuyRequest;
  /** Set when the step is also asking the buyer to finish paying for an order. */
  readonly resumeOrganizationId?: string;
}

function useTeamPlanController() {
  const { port, signedIn } = useSdkworkTeamSurfaceRuntime();
  const includeSeatRoster = useSdkworkTeamIncludeSeatRoster();
  const [state, setState] = useState<TeamPlanState>(INITIAL_TEAM_PLAN_STATE);

  const run = useCallback(async (silent: boolean): Promise<void> => {
    // A guest owns no organization and no team subscription. Asking for them
    // would answer 401 from two account-scoped endpoints and bury the public
    // catalog under an error notice, so the controller settles on an empty
    // bootstrapped state and lets the plan cards stay on screen.
    if (signedIn === false) {
      setState({ ...INITIAL_TEAM_PLAN_STATE, isBootstrapped: true });
      return;
    }
    setState((current) => (
      silent ? current : { ...current, isLoading: true, lastError: null }
    ));

    // The organization list is read independently: a personal/platform-scoped
    // session fails the overview with `organization_scope_required`, and this
    // list is exactly what the surface needs to render in that state.
    const membershipsResult = await Promise.allSettled([port.listOwnMemberships()]);
    const ownMemberships = membershipsResult[0].status === "fulfilled"
      ? membershipsResult[0].value
      : undefined;
    // A failed memberships read is a distinct state from "the account has
    // no organization": the checkout modal must say so (and offer retry)
    // instead of routing the buyer into enterprise certification.
    const ownMembershipsFailed = membershipsResult[0].status === "rejected";

    try {
      const snapshot = await loadSdkworkTeamSnapshot(port, ownMemberships, { includeSeatRoster });
      setState((current) => ({
        isBootstrapped: true,
        isLoading: false,
        lastError: null,
        ownMemberships: ownMemberships ?? current.ownMemberships,
        ownMembershipsFailed,
        snapshot,
      }));
    } catch (error) {
      const normalized = normalizeSdkworkTeamError(error);
      setState((current) => (
        silent && current.snapshot
          // A background refresh never replaces a valid snapshot with an error.
          ? {
            ...current,
            isBootstrapped: true,
            isLoading: false,
            ownMembershipsFailed,
            ...(ownMemberships ? { ownMemberships } : {}),
          }
          : {
            ...current,
            isBootstrapped: true,
            isLoading: false,
            lastError: normalized,
            ownMembershipsFailed,
            ...(ownMemberships ? { ownMemberships } : {}),
          }
      ));
    }
  }, [includeSeatRoster, port, signedIn]);

  const bootstrap = useCallback(() => run(false), [run]);

  const refresh = useCallback(() => {
    void run(true).catch(() => undefined);
  }, [run]);

  /**
   * Applies the overview a seat mutation or policy update returned.
   *
   * The roster and the seat map are unchanged by a policy update, so only the
   * membership-owned facts and the seat-overflow derivation are refreshed.
   */
  const replaceOverview = useCallback((overview: SdkworkTeamSubscriptionOverview) => {
    setState((current) => {
      if (!current.snapshot) {
        return current;
      }
      const composition = applyOverviewToComposition(current.snapshot.composition, overview);
      return {
        ...current,
        isBootstrapped: true,
        isLoading: false,
        lastError: null,
        snapshot: { ...current.snapshot, composition, overview },
      };
    });
  }, []);

  return { bootstrap, refresh, replaceOverview, state };
}

/** Maps an order payment onto the catalog checkout payment the host dialog reads. */
function toCatalogCheckoutPayment(
  payment: SdkworkTeamCheckoutPayment,
): SdkworkSubscriptionCatalogCheckoutPayment {
  return {
    ...(payment.amountCny === undefined ? {} : { amountCny: payment.amountCny }),
    ...(payment.expiresAt ? { expiresAt: payment.expiresAt } : {}),
    ...(payment.orderId ? { orderId: payment.orderId } : {}),
    ...(payment.qrCode || payment.cashierUrl
      ? { qrCode: payment.qrCode ?? payment.cashierUrl }
      : {}),
    status: payment.status,
  };
}

/**
 * Presents an already-created team payment through the personal checkout
 * contract, so the host dialog reuses the order QR/countdown/polling UI.
 */
function toPurchaseResult(payment: SdkworkTeamCheckoutPayment): SdkworkSubscriptionPurchaseResult {
  return {
    amountCny: payment.amountCny ?? null,
    durationDays: null,
    packageId: null,
    status: payment.status,
    ...(payment.cashierUrl ? { cashierUrl: payment.cashierUrl } : {}),
    ...(payment.expiresAt ? { expiresAt: payment.expiresAt } : {}),
    ...(payment.orderId ? { orderId: payment.orderId } : {}),
    ...(payment.qrCode ? { qrCode: payment.qrCode } : {}),
  };
}

/**
 * Renders the organization (team) subscription surface.
 *
 * @returns the team surface mounted by the shared catalog page.
 */
export interface SdkworkTeamSubscriptionSurfaceProps {
  /**
   * Host-controlled refresh signal. Bumping the value re-reads the
   * organization overview without remounting the surface; a host uses it after
   * a coupon redemption activates a subscription. Omitted means no change.
   */
  refreshToken?: number;
}

export function SdkworkTeamSubscriptionSurface({
  refreshToken = 0,
}: SdkworkTeamSubscriptionSurfaceProps = {}) {
  const {
    port,
    onLoginRequired,
    onNotify,
    checkoutModal: CheckoutModal,
    locale,
    signedIn,
    showOrganizationHeader: showOrganizationHeaderFlag,
  } = useSdkworkTeamSurfaceRuntime();
  const seatPermissions = useSdkworkTeamSeatPermissions();
  const includeSeatRoster = useSdkworkTeamIncludeSeatRoster();
  const copy = useSdkworkTeamTranslate();
  const { bootstrap, refresh, replaceOverview, state } = useTeamPlanController();
  const lastRefreshTokenRef = useRef(refreshToken);
  const planModeTopRef = useRef<HTMLDivElement | null>(null);
  const [isExpanding, setIsExpanding] = useState(false);
  const [isRenewing, setIsRenewing] = useState(false);
  const [checkout, setCheckout] = useState<PendingTeamCheckout | null>(null);
  const [organizationNames, setOrganizationNames] = useState<Record<string, string>>({});
  const [isBinding, setIsBinding] = useState(false);
  const [bindErrorReason, setBindErrorReason] = useState<SdkworkTeamErrorReason | null>(null);
  /**
   * The purchase waiting for a billing organization.
   *
   * Never set for a buyer with exactly one organization: that path goes straight
   * to payment, because a one-option dialog is a question nobody needs to
   * answer.
   */
  const [pendingConfirmation, setPendingConfirmation] =
    useState<PendingOrganizationConfirmation | null>(null);
  const [confirmationBusy, setConfirmationBusy] = useState(false);
  const [confirmationError, setConfirmationError] = useState<string | null>(null);
  const [confirmationRequiresSignIn, setConfirmationRequiresSignIn] = useState(false);
  /**
   * Package a guest was about to buy when the sign-in handoff took them away.
   *
   * A page-owned value, so it outlives the sign-in round trip; the plan cards
   * open on that package's billing cycle once the viewer comes back signed in.
   */
  const [resumePackageId, setResumePackageId] = useState<string | undefined>(undefined);

  useEffect(() => {
    if (!state.isBootstrapped && !state.isLoading && !state.lastError) {
      void bootstrap().catch(() => undefined);
    }
  }, [bootstrap, state.isBootstrapped, state.isLoading, state.lastError]);

  useEffect(() => {
    if (lastRefreshTokenRef.current === refreshToken) {
      return;
    }
    lastRefreshTokenRef.current = refreshToken;
    refresh();
  }, [refresh, refreshToken]);

  // Entering renew/upgrade or seat expansion swaps the plan cards in above the
  // summary. Bring their back control into view so the mode never looks like a
  // dead-end page reached without a way out.
  useEffect(() => {
    if (!isExpanding && !isRenewing) {
      return;
    }
    planModeTopRef.current?.scrollIntoView?.({ block: "start" });
  }, [isExpanding, isRenewing]);

  const overview = state.snapshot?.overview;
  const organizations = resolveTeamOrganizationChoices(
    state.ownMemberships,
    overview?.organizationId,
  );

  // Display names are permission-gated in IAM; a failed read falls back to the
  // organization id and never blocks the switch list.
  useEffect(() => {
    const targets = organizations
      .filter((organization) => organizationNames[organization.organizationId] === undefined)
      .slice(0, ORGANIZATION_NAME_LIMIT);
    if (targets.length === 0) {
      return undefined;
    }
    let active = true;
    void Promise.all(targets.map(async (organization) => {
      const name = await port.loadOrganizationName(organization.organizationId)
        .catch(() => undefined);
      return [organization.organizationId, name] as const;
    })).then((entries) => {
      if (!active) {
        return;
      }
      setOrganizationNames((current) => {
        const next = { ...current };
        for (const [organizationId, name] of entries) {
          if (name) {
            next[organizationId] = name;
          }
        }
        return next;
      });
    });
    return () => {
      active = false;
    };
  }, [organizationNames, organizations, port]);

  const organizationChoices: SdkworkTeamOrganizationChoice[] = organizations.map(
    (organization) => {
      const name = organizationNames[organization.organizationId];
      return name ? { ...organization, organizationName: name } : organization;
    },
  );

  /**
   * Binds the paid-but-unbound team subscription to the selected organization.
   *
   * On success the whole team surface re-reads its snapshot, which is what turns
   * the bind panel into the bound summary plus the seat directory.
   */
  const handleBindOrganization = useCallback((organizationId: string): void => {
    if (isBinding) {
      return;
    }
    setIsBinding(true);
    setBindErrorReason(null);
    void port.bindOrganization(organizationId)
      .then(() => {
        onNotify(
          copy("token_plan.team.bind_success", "团队订阅已绑定到组织，现在可以分配席位了。"),
          "success",
        );
        return bootstrap();
      })
      .catch((error: unknown) => {
        setBindErrorReason(normalizeSdkworkTeamError(error).reason);
      })
      .finally(() => {
        setIsBinding(false);
      });
  }, [bootstrap, copy, isBinding, onNotify, port]);

  /**
   * Creates the order once the billing organization is settled.
   *
   * The session must already run as that organization when this runs: an order
   * is created against the authenticated principal, and a mismatch would bill the
   * wrong company.
   */
  const createOrder = useCallback(async (request: SdkworkTeamBuyRequest): Promise<void> => {
    const payment = await port.startCheckout({
      // The card derives the order action from the live subscription: a first
      // purchase opens a subscription, an existing one renews, a higher plan
      // upgrades it and expansion adds seats.
      action: request.action,
      packageId: request.packageId,
      seats: request.seats,
    });
    setCheckout({
      mode: request.mode,
      action: request.action,
      payment,
      plan: {
        audience: "team",
        id: payment.orderId ?? request.packageId,
        membershipTierKey: "team",
        name: request.packageName,
        packageNumericId: 0,
        packagePeriodLabel: request.periodLabel,
        priceLabel: formatTeamCnyAmount(request.total),
        ...(request.originalPriceLabel ? { originalPrice: request.originalPriceLabel } : {}),
      },
    });
  }, [port]);

  /**
   * Switches the session to the chosen organization, then creates the order.
   *
   * A platform-scoped session cannot create an organization-billed order until
   * it is re-scoped, so the switch is part of the transaction, not a side step.
   */
  const switchThenCreateOrder = useCallback(
    async (request: SdkworkTeamBuyRequest, organizationId: string): Promise<void> => {
      await port.switchOrganization(organizationId);
      await createOrder(request);
    },
    [createOrder, port],
  );

  /**
   * Starts a seat purchase, resolving the billing organization first.
   *
   * Three states, in industry order:
   *
   * 1. **No organization** — an org-billed purchase has no payer. The purchase
   *    step explains that and offers enterprise certification, which verifies the
   *    company and creates its organization; the buyer returns to this same
   *    purchase afterwards.
   * 2. **Exactly one organization** — there is nothing to choose. The order is
   *    created immediately against that organization (switching the session when
   *    it is not the current scope) and payment opens.
   * 3. **Several organizations** — the confirmation step asks which one pays,
   *    preselected on the current scope, and creates the order on confirm.
   *
   * A guest never reaches the order service: the payment needs an owner, so the
   * request hands off to the host sign-in surface instead, matching the personal
   * catalog. The card reports success so it does not paint a checkout error over
   * the handoff.
   */
  const startCheckout = useCallback(async (request: SdkworkTeamBuyRequest): Promise<void> => {
    if (signedIn === false) {
      setResumePackageId(request.packageId);
      onLoginRequired();
      return;
    }
    setResumePackageId(undefined);
    setConfirmationRequiresSignIn(false);
    const targets = organizationChoices.filter(
      (organization) => organization.organizationId.trim().length > 0,
    );

    if (targets.length === 0) {
      // State 1: no organization to bill. Ask the buyer to certify a company.
      setPendingConfirmation({ request });
      return;
    }
    if (targets.length === 1) {
      // State 2: one organization, no question to ask. Pay immediately.
      const [only] = targets;
      if (only === undefined) {
        setPendingConfirmation({ request });
        return;
      }
      setConfirmationBusy(true);
      try {
        if (only.isCurrent) {
          await createOrder(request);
        } else {
          await switchThenCreateOrder(request, only.organizationId);
        }
        setPendingConfirmation(null);
        setConfirmationError(null);
      } catch (error) {
        // Re-scoping or order creation failed. Keep the buyer in the flow with
        // the reason on screen: for `organization_sign_in_required` that is the
        // sign-in prompt, which the purchase step renders beside the retry.
        const normalized = normalizeSdkworkTeamError(error);
        const failure = resolveTeamPlanErrorCopy(normalized.reason);
        setPendingConfirmation({ request });
        setConfirmationError(copy(failure.key, failure.fallback));
        setConfirmationRequiresSignIn(normalized.reason === "organization_sign_in_required");
      } finally {
        setConfirmationBusy(false);
      }
      return;
    }
    // State 3: several organizations. The buyer picks who pays.
    setPendingConfirmation({ request });
  }, [
    createOrder,
    onLoginRequired,
    organizationChoices,
    signedIn,
    switchThenCreateOrder,
  ]);

  /**
   * Applies the buyer's billing-organization decision and creates the order.
   *
   * Cancelling returns the buyer to the plans with nothing bought; confirming
   * re-scopes the session when needed and then opens payment, exactly like the
   * single-organization path.
   */
  const handleOrganizationDecision = useCallback(
    (decision: SdkworkTeamCheckoutOrganizationDecision): void => {
      const pending = pendingConfirmation;
      if (pending === null || confirmationBusy) {
        return;
      }
      if (decision.kind === "cancel") {
        setPendingConfirmation(null);
        setConfirmationError(null);
        setConfirmationRequiresSignIn(false);
        return;
      }
      const target = organizationChoices.find(
        (organization) => organization.organizationId === decision.organizationId,
      );
      setConfirmationBusy(true);
      setConfirmationError(null);
      const run = target?.isCurrent
        ? createOrder(pending.request)
        : switchThenCreateOrder(pending.request, decision.organizationId);
      void run
        .then(() => {
          setPendingConfirmation(null);
          setConfirmationRequiresSignIn(false);
        })
        .catch((error: unknown) => {
          const normalized = normalizeSdkworkTeamError(error);
          const failure = resolveTeamPlanErrorCopy(normalized.reason);
          setConfirmationError(copy(failure.key, failure.fallback));
          setConfirmationRequiresSignIn(normalized.reason === "organization_sign_in_required");
        })
        .finally(() => {
          setConfirmationBusy(false);
        });
    },
    [
      confirmationBusy,
      copy,
      createOrder,
      organizationChoices,
      pendingConfirmation,
      switchThenCreateOrder,
    ],
  );

  /**
   * Hands a buyer with no organization to the host's enterprise certification.
   *
   * The purchase is remembered so the surface resumes it: after certification the
   * account owns an organization, and re-opening the plan cards with the chosen
   * package restores the intent instead of asking the buyer to rebuild it.
   */
  const handleStartEnterpriseCertification = useCallback((): void => {
    const pending = pendingConfirmation;
    setPendingConfirmation(null);
    if (pending) {
      setResumePackageId(pending.request.packageId);
    }
    port.startEnterpriseCertification?.();
  }, [pendingConfirmation, port]);

  const closeCheckout = useCallback(() => { setCheckout(null) }, []);

  const handlePaymentStatus = useCallback(
    async (orderId: string): Promise<SdkworkSubscriptionCatalogCheckoutPayment> => (
      toCatalogCheckoutPayment(await port.getCheckoutStatus(orderId))
    ),
    [port],
  );

  const handlePurchase = useCallback(async (): Promise<SdkworkSubscriptionPurchaseResult> => {
    if (!checkout) {
      throw normalizeSdkworkTeamError(new Error("No team checkout has been started."));
    }
    return toPurchaseResult(checkout.payment);
  }, [checkout]);

  const handlePaymentCompleted = useCallback(
    async (payment: SdkworkSubscriptionCatalogCheckoutPayment): Promise<void> => {
      if (payment.status !== "completed" || checkout === null) {
        return;
      }
      onNotify(
        checkout.action === "add_seats"
          ? copy("token_plan.team.add_seats_success", "席位已增加到团队订阅，现在可以分配给成员。")
          : checkout.action === "renew" || checkout.action === "upgrade"
            ? copy(
              "token_plan.team.change_success",
              "团队订阅已续费或升级，权益已更新。",
            )
            : copy("token_plan.team.checkout_success", "团队订阅已开通，现在可以为成员分配席位。"),
        "success",
      );
      setCheckout(null);
      setIsExpanding(false);
      setIsRenewing(false);
      refresh();
    },
    [checkout, copy, onNotify, refresh],
  );

  const snapshot = state.snapshot;
  const composition = snapshot?.composition;

  const lastError = state.lastError;
  const errorCopy = lastError ? resolveTeamPlanErrorCopy(lastError.reason) : null;
  // A team subscription bought before an organization was chosen: the surface
  // shows the plan cards (first purchase) or the bind step (after payment)
  // instead of the organization-scoped summary.
  const isUnbound = overview ? isSdkworkTeamSubscriptionUnbound(overview) : false;
  // Only a genuinely active paid term can be expanded. An expired or
  // grace-period subscription may be renewed/upgraded, but `add_seats` is
  // rejected by the backend until the term is active again.
  const teamStatus = overview?.status ?? "active";
  const canExpandSubscription = teamStatus === "active";
  const canRenewOrUpgradeSubscription =
    teamStatus === "active"
    || teamStatus === "grace_period"
    || teamStatus === "expired";
  const viewerRoleCopy = teamOrganizationRoleLabelKey(composition?.viewerRole);
  const roleCopy = ROLE_COPY[composition?.viewerRole ?? ""] ?? viewerRoleCopy ?? null;
  const organizationName = composition?.organizationName?.trim()
    || composition?.organizationId?.trim()
    || "";
  // The page never announces a missing organization up front: the buyer sees
  // the plans, and the billing organization is resolved when the order starts.
  const showOrganizationHeader = showOrganizationHeaderFlag !== false
    && (isUnbound || organizationName.length > 0);
  const organizationTitle = isUnbound
    ? copy("token_plan.team.unbound_title", "尚未绑定组织")
    : organizationName;

  return (
    <div
      className="mx-auto w-full max-w-7xl px-4 pb-10 md:px-6 lg:px-8"
      data-team-plan-surface
    >
      <CheckoutModal
        isOpen={checkout !== null}
        onClose={closeCheckout}
        onPaymentCompleted={handlePaymentCompleted}
        onPaymentStatus={handlePaymentStatus}
        onPurchase={handlePurchase}
        plan={checkout?.plan ?? null}
      />

      {pendingConfirmation ? (
        <SdkworkTeamCheckoutOrganizationModal
          amountLabel={formatTeamCnyAmount(pendingConfirmation.request.total)}
          organizationsUnavailable={state.ownMembershipsFailed}
          {...(confirmationError === null ? {} : { errorMessage: confirmationError })}
          isBusy={confirmationBusy}
          onConfirm={handleOrganizationDecision}
          {...(port.startEnterpriseCertification === undefined
            ? { canStartEnterpriseCertification: false }
            : { onStartEnterpriseCertification: handleStartEnterpriseCertification })}
          onRetryOrganizations={() => { void bootstrap().catch(() => undefined); }}
          onSignIn={onLoginRequired}
          requiresSignIn={confirmationRequiresSignIn}
          organizations={organizationChoices}
          planSummary={`${pendingConfirmation.request.packageName} · ${copy(
            "token_plan.team.confirm_seats",
            "{{seats}} 个席位 / {{period}}",
          )
            .replace("{{seats}}", String(pendingConfirmation.request.seats))
            .replace("{{period}}", pendingConfirmation.request.periodLabel)}`}
        />
      ) : null}

      {state.isLoading && !overview ? (
        <LoadingBlock label={copy("token_plan.team.loading", "正在加载团队订阅…")} />
      ) : null}

      {/*
        A guest owns no organization and no team subscription, so there is
        nothing account-scoped to summarize. The public catalog is the whole
        page here: plan cards with per-seat prices, the seat stepper, and the
        total, and every purchase hands off to sign-in. This branch precedes the
        error branch because a guest bootstraps with no error at all.
      */}
      {signedIn === false && !overview ? (
        <div className="space-y-5" data-team-plan-guest>
          <SdkworkTeamPlanCards
            initialSeats={0}
            mode="subscribe"
            onBuy={startCheckout}
            {...(resumePackageId === undefined ? {} : { restorePackageId: resumePackageId })}
          />
        </div>
      ) : null}

      {signedIn !== false && !overview && lastError && errorCopy ? (
        <div className="mt-2" data-team-plan-error={lastError.reason}>
          {lastError.reason === "unauthenticated" ? (
            <StatusNotice
              title={copy("errors.result.40101", "需要登录后继续。")}
              tone="warning"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <span className="text-sm">{copy("errors.result.40101", "需要登录后继续。")}</span>
                <Button onClick={onLoginRequired} type="button">
                  <LogIn aria-hidden="true" className="h-4 w-4" />
                  {copy("nav.signin", "登录")}
                </Button>
              </div>
            </StatusNotice>
          ) : lastError.reason === "organization_scope_required" ? (
            /*
              A platform-scoped session has no organization to summarize yet.
              That is not a page-level judgment: the plans stay on screen, and
              the billing organization is resolved when the buyer starts the
              order — one organization goes straight to payment, several ask
              once, and none routes into enterprise certification.
            */
            <div className="mt-4 space-y-4">
              <SdkworkTeamPlanCards
                initialSeats={0}
                mode="subscribe"
                onBuy={startCheckout}
                {...(resumePackageId === undefined ? {} : { restorePackageId: resumePackageId })}
              />
            </div>
          ) : (
            <StatusNotice
              title={copy("token_plan.team.load_failed", "团队订阅加载失败。")}
              tone="danger"
            >
              <div className="flex flex-wrap items-center justify-between gap-3">
                <span className="text-sm">{copy(errorCopy.key, errorCopy.fallback)}</span>
                <Button
                  disabled={state.isLoading}
                  loading={state.isLoading}
                  onClick={() => void bootstrap().catch(() => undefined)}
                  size="sm"
                  type="button"
                  variant="ghost"
                >
                  <RefreshCw aria-hidden="true" className="h-4 w-4" />
                  {copy("token_plan.team.retry", "重试")}
                </Button>
              </div>
            </StatusNotice>
          )}
        </div>
      ) : null}

      {overview && composition ? (
        <>
          {/*
            No page-level organization list.

            The organization a purchase is billed to is decided in the purchase
            step, so the page never asks the buyer to pick a scope before they
            know what they are buying. The header states the organization the
            current session manages (which is what the seat directory below
            operates on), and the purchase step asks again — precisely, and only
            when more than one organization actually exists.
          */}
          {showOrganizationHeader ? (
            <header
              className="mb-6 flex flex-col gap-3 sm:flex-row sm:items-end sm:justify-between"
              data-team-plan-header
            >
              <div className="min-w-0">
                <p className="text-xs font-semibold uppercase tracking-[0.16em] text-slate-500 dark:text-slate-400">
                  {copy("token_plan.team.org_label", "所属组织")}
                </p>
                <div className="mt-1 flex flex-wrap items-center gap-2">
                  <Building2 aria-hidden="true" className="h-5 w-5 shrink-0 text-slate-400" />
                  <h1 className="min-w-0 truncate text-2xl font-semibold tracking-tight text-slate-950 dark:text-white">
                    {organizationTitle}
                  </h1>
                  {!isUnbound && roleCopy ? (
                    <span className="inline-flex items-center gap-1 rounded-md bg-slate-100 px-2 py-1 text-xs font-semibold text-slate-700 dark:bg-white/10 dark:text-slate-200">
                      <ShieldCheck aria-hidden="true" className="h-3 w-3" />
                      {copy(roleCopy.key, roleCopy.fallback)}
                    </span>
                  ) : null}
                </div>
                <p className="mt-1 max-w-2xl text-sm leading-6 text-slate-500 dark:text-slate-400">
                  {isUnbound
                    ? copy(
                      "token_plan.team.unbound_hint",
                      "团队订阅已购买成功。选择一个组织完成绑定后，即可把席位分配给团队成员。",
                    )
                    : copy(
                      "token_plan.team.subtitle",
                      "一个组织、一张账单，席位分配给团队成员。",
                    )}
                </p>
              </div>

              <Button
                className="self-start sm:self-auto"
                disabled={state.isLoading}
                loading={state.isLoading}
                onClick={() => void bootstrap().catch(() => undefined)}
                size="sm"
                type="button"
                variant="ghost"
              >
                <RefreshCw aria-hidden="true" className="h-4 w-4" />
                {copy("token_plan.team.retry", "重试")}
              </Button>
            </header>
          ) : null}

          {overview.hasSubscription && !isUnbound ? (
            <div className="space-y-5">
              {isExpanding || isRenewing ? (
                <div className="flex" ref={planModeTopRef}>
                  <Button
                    onClick={() => {
                      setIsExpanding(false);
                      setIsRenewing(false);
                    }}
                    size="sm"
                    type="button"
                    variant="ghost"
                  >
                    <ArrowLeft aria-hidden="true" className="h-4 w-4" />
                    {copy("token_plan.team.back_to_overview", "返回订阅概览")}
                  </Button>
                </div>
              ) : null}

              {isExpanding ? (
                <SdkworkTeamPlanCards
                  currentPlanId={overview.planId}
                  initialSeats={overview.seatsPurchased}
                  mode="expand"
                  onBuy={startCheckout}
                />
              ) : isRenewing ? (
                <SdkworkTeamPlanCards
                  currentPlanRank={Number(overview.planRank ?? 0)}
                  hasActiveSubscription
                  initialSeats={overview.seatsPurchased}
                  mode="subscribe"
                  onBuy={startCheckout}
                />
              ) : null}

              <SdkworkTeamSubscriptionSummary
                composition={composition}
                locale={locale}
                onManagePlan={composition.canManageSeats
                  && canRenewOrUpgradeSubscription
                  && !isExpanding
                  && !isRenewing
                  ? () => { setIsRenewing(true) }
                  : undefined}
                onBuyMoreSeats={
                  composition.canManageSeats && canExpandSubscription && !isExpanding
                    ? () => {
                      setIsRenewing(false);
                      setIsExpanding(true);
                    }
                    : undefined
                }
                overview={overview}
              />

              {includeSeatRoster ? (
                <SdkworkTeamSeatDirectory
                  canManageSeats={composition.canManageSeats && seatPermissions.manage}
                  onNotify={onNotify}
                  onSeatChanged={refresh}
                  organizationId={composition.organizationId}
                  overview={overview}
                  seatAssignments={snapshot?.seatAssignments ?? []}
                />
              ) : null}

              {includeSeatRoster && seatPermissions.manage ? (
                <SdkworkTeamSeatPolicyPanel
                  onNotify={onNotify}
                  onUpdated={replaceOverview}
                  overview={overview}
                />
              ) : null}
            </div>
          ) : overview.hasSubscription && isUnbound ? (
            // Paid team seats waiting for an organization: the bind step replaces
            // the seat directory, and a second purchase is not offered because a
            // buyer may own at most one unbound team subscription.
            <div className="space-y-5">
              <SdkworkTeamOrganizationBindPanel
                {...(bindErrorReason ? { errorReason: bindErrorReason } : {})}
                isBinding={isBinding}
                onBind={handleBindOrganization}
                onDismissError={() => { setBindErrorReason(null) }}
                organizations={organizationChoices}
                seatsPurchased={overview.seatsPurchased}
              />

              <SdkworkTeamSubscriptionSummary
                composition={composition}
                locale={locale}
                overview={overview}
              />
            </div>
          ) : (
            <div className="space-y-5">
              <SdkworkTeamPlanCards
                initialSeats={0}
                mode="subscribe"
                onBuy={startCheckout}
                {...(resumePackageId === undefined ? {} : { restorePackageId: resumePackageId })}
              />
              {isUnbound && organizationChoices.length > 0 ? (
                <SdkworkTeamOrganizationBindPanel
                  {...(bindErrorReason ? { errorReason: bindErrorReason } : {})}
                  isBinding={isBinding}
                  onBind={handleBindOrganization}
                  onDismissError={() => { setBindErrorReason(null) }}
                  organizations={organizationChoices}
                  seatsPurchased={0}
                />
              ) : null}
            </div>
          )}
        </>
      ) : null}
    </div>
  );
}
