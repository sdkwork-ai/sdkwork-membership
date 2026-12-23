import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { SdkworkThemeProvider } from "@sdkwork/ui-pc-react/theme";

import {
  SdkworkSubscriptionCatalogPage,
  SdkworkTeamSubscriptionError,
  createSdkworkSubscriptionCatalogController,
  type SdkworkSubscriptionCatalogCheckoutModalProps,
  type SdkworkSubscriptionCatalogData,
  type SdkworkSubscriptionCatalogTeamProps,
  type SdkworkTeamCheckoutInput,
  type SdkworkTeamCheckoutPayment,
  type SdkworkTeamOwnMembership,
  type SdkworkTeamPackage,
  type SdkworkTeamRosterPage,
  type SdkworkTeamSeatAssignment,
  type SdkworkTeamSubscriptionOverview,
  type SdkworkTeamSubscriptionPort,
} from "../src";

/** A team organization the account belongs to (not the platform organization). */
const TEAM_ORGANIZATION_ID = "org-team";

afterEach(() => {
  vi.clearAllMocks();
});

function buildCatalog(): SdkworkSubscriptionCatalogData {
  return {
    benefitsByRank: {},
    billingCycles: [{ label: "Monthly" }],
    comparisonCategories: [],
    memberSummary: null,
    packageGroupIds: [],
    packageGroups: [],
    plans: [],
  };
}

function CheckoutModalStub({
  isOpen,
  plan,
}: SdkworkSubscriptionCatalogCheckoutModalProps) {
  return (
    <div
      data-checkout-open={isOpen ? "true" : "false"}
      data-plan-id={plan?.id ?? ""}
      data-testid="team-checkout-modal"
    />
  );
}

const TEAM_PACKAGE: SdkworkTeamPackage = {
  id: "42",
  name: "Team Pro Monthly",
  planId: "plan-1",
  planName: "Team Pro",
  planRank: "1",
  price: "19.9",
  recommended: true,
  recurrenceCycle: "month",
  seatMax: "50",
  seatMin: "5",
  seatPointsAmount: "1000",
  sortWeight: "1",
};

interface FakePortOptions {
  overview: SdkworkTeamSubscriptionOverview;
  /** Overview the bind call returns; defaults to the current one when omitted. */
  boundOverview?: SdkworkTeamSubscriptionOverview;
  /** Rejects the bind call with this failure. */
  bindError?: SdkworkTeamSubscriptionError;
  /** Rejects every overview read with this failure (scope-required states). */
  overviewError?: SdkworkTeamSubscriptionError;
  /** Own memberships the organization selector lists. */
  memberships?: SdkworkTeamOwnMembership[];
  /** Rejects the organization switch with this failure. */
  switchError?: SdkworkTeamSubscriptionError;
  /** Runs after a switch is accepted, so the fake backend can change scope. */
  onSwitched?: (organizationId: string) => void;
  /** Opens the host enterprise certification flow; omitted means unwired. */
  startEnterpriseCertification?: () => void;
  owner?: boolean;
  roster?: SdkworkTeamRosterPage;
  seatAssignments?: SdkworkTeamSeatAssignment[];
}

function createFakePort(options: FakePortOptions) {
  const startCheckout = vi.fn<
    (input: SdkworkTeamCheckoutInput) => Promise<SdkworkTeamCheckoutPayment>
  >(async () => ({
    orderId: "order-9",
    qrCode: "weixin://pay/9",
    status: "pending",
  }));
  const switchOrganization = vi.fn(async (organizationId: string) => {
    await Promise.resolve(organizationId);
    if (options.switchError !== undefined) {
      throw options.switchError;
    }
    if (options.onSwitched !== undefined) {
      options.onSwitched(organizationId);
    }
  });
  const port: SdkworkTeamSubscriptionPort = {
    assignSeat: vi.fn(async (userId: string) => ({ assignedAt: "", seatNo: 4, userId })),
    bindOrganization: vi.fn(async (organizationId: string) => {
      if (options.bindError !== undefined) {
        throw options.bindError;
      }
      return options.boundOverview ?? { ...options.overview, organizationId };
    }),
    getCheckoutStatus: vi.fn(async () => ({
      orderId: "order-9",
      qrCode: "weixin://pay/9",
      status: "pending" as const,
    })),
    getOverview: vi.fn(async () => {
      if (options.overviewError !== undefined) {
        throw options.overviewError;
      }
      return options.overview;
    }),
    // `memberships` is the authoritative organization list when supplied; the
    // default derives exactly one from the overview so a single-organization
    // case does not have to restate it.
    listOwnMemberships: vi.fn(async () => (options.memberships !== undefined
      ? options.memberships
      : [{
        isPrimary: true,
        organizationId: options.overview.organizationId,
        role: options.owner === false ? "member" as const : "owner" as const,
        status: "active",
      }])),
    listPackages: vi.fn(async () => [TEAM_PACKAGE]),
    listPackageGroups: vi.fn(async () => []),
    listRosterPage: vi.fn(async () => options.roster ?? {
      hasMore: false,
      items: [],
      page: 1,
      pageSize: 10,
      total: 0,
    }),
    listSeatAssignments: vi.fn(async () => options.seatAssignments ?? []),
    loadOrganizationName: vi.fn(async (organizationId: string) => (
      organizationId === TEAM_ORGANIZATION_ID ? "Acme Team" : "Acme"
    )),
    reconcileSeats: vi.fn(async () => ({ revokedCount: 0, seatsPurchased: 0, seatsUsed: 0 })),
    allocateSeats: vi.fn(async () => []),
    revokeSeat: vi.fn(async () => undefined),
    startCheckout,
    ...(options.startEnterpriseCertification === undefined
      ? {}
      : { startEnterpriseCertification: options.startEnterpriseCertification }),
    switchOrganization,
    updateSeatPolicy: vi.fn(async () => options.overview),
  };
  return { port, startCheckout, switchOrganization };
}

function renderPage(team?: SdkworkSubscriptionCatalogTeamProps, onLoginRequired?: () => void) {
  const controller = createSdkworkSubscriptionCatalogController({
    service: { getCatalog: async () => buildCatalog() },
  });
  return render(
    <SdkworkThemeProvider defaultTheme="light">
      <SdkworkSubscriptionCatalogPage
        catalogController={controller}
        components={{
          checkoutModal: CheckoutModalStub,
          pointsDetailsModal: () => null,
          pointsPurchaseModal: () => null,
          redeemModal: () => null,
        }}
        onLoginRequired={onLoginRequired}
        team={team}
      />
    </SdkworkThemeProvider>,
  );
}

const FULL_SEAT_ACCESS: Pick<
  SdkworkSubscriptionCatalogTeamProps,
  "seatPermissions" | "includeSeatRoster"
> = {
  seatPermissions: { read: true, manage: true, export: true, subscriptionRead: true },
  includeSeatRoster: true,
};

const personalOverview: SdkworkTeamSubscriptionOverview = {
  autoAssignSeat: true,
  hasSubscription: false,
  organizationId: "org-1",
  seatPolicy: "strict",
  seatsAvailable: 0,
  seatsPurchased: 0,
  seatsUsed: 0,
};

/**
 * The page renders its personal checkout modal and the team surface renders its
 * own instance of the same host component, so the open one is read by state.
 * @param view - the rendered page.
 * @returns the plan id of the opened checkout, or null while all are closed.
 */
function openedCheckoutPlanId(view: ReturnType<typeof render>): string | null {
  const opened = view
    .getAllByTestId("team-checkout-modal")
    .find((element) => element.getAttribute("data-checkout-open") === "true");
  return opened?.getAttribute("data-plan-id") ?? null;
}

describe("shared subscription catalog team capability", () => {
  it("renders no audience switch when the host omits the team port", async () => {
    const view = renderPage();
    await waitFor(() => {
      expect(view.container.querySelector("[data-token-plan-audience-tabs]")).toBeNull();
    });
  });

  it("switches to the team surface and starts a seat checkout through the port", async () => {
    const { port, startCheckout } = createFakePort({ overview: personalOverview });
    const view = renderPage({ port });

    const tabs = await view.container.querySelectorAll("[data-token-plan-audience-tabs]");
    expect(tabs).toHaveLength(1);
    expect(view.container.querySelector("[data-team-plan-surface]")).toBeNull();

    fireEvent.click(screen.getByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-plan-surface]")).not.toBeNull();
    });
    const teamPlan = await screen.findByRole("button", { name: /订阅 5 个席位/u });
    fireEvent.click(teamPlan);

    await waitFor(() => {
      expect(startCheckout).toHaveBeenCalledWith({
        action: "purchase",
        packageId: "42",
        seats: 5,
      });
    });
    await waitFor(() => {
      expect(openedCheckoutPlanId(view)).toBe("order-9");
    });
    expect(port.listPackages).toHaveBeenCalled();
  });

  it("shows a guest the team catalog and hands the purchase to sign-in", async () => {
    const { port, startCheckout } = createFakePort({ overview: personalOverview });
    const onLoginRequired = vi.fn();
    const view = renderPage({ port, signedIn: false }, onLoginRequired);

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));    // The public catalog is the whole page: plan cards with the per-seat price
    // and the computed total, and no organization error notice.
    await waitFor(() => {
      expect(view.container.querySelector("[data-team-plan-guest]")).not.toBeNull();
    });
    expect(view.container.querySelector("[data-team-plan-card]")).not.toBeNull();
    expect(view.container.querySelector("[data-team-plan-error]")).toBeNull();
    expect(screen.getAllByText("¥99.50").length).toBeGreaterThan(0);

    // Nothing account-scoped is read for a guest.
    expect(port.listOwnMemberships).not.toHaveBeenCalled();
    expect(port.getOverview).not.toHaveBeenCalled();

    // The purchase itself needs an owner: it hands off to sign-in, and no
    // checkout is started.
    fireEvent.click(screen.getByRole("button", { name: /登录后订阅/u }));
    expect(onLoginRequired).toHaveBeenCalledTimes(1);
    expect(startCheckout).not.toHaveBeenCalled();
    expect(openedCheckoutPlanId(view)).toBeNull();
  });

  it("renders the active team summary, seat directory, and policy for an owner", async () => {
    const { port } = createFakePort({
      overview: {
        autoAssignSeat: true,
        expiresAt: "2026-12-31T00:00:00Z",
        hasSubscription: true,
        organizationId: "org-1",
        planName: "Team Pro",
        seatPolicy: "strict",
        seatsAvailable: 1,
        seatsPurchased: 3,
        seatsUsed: 2,
      },
      roster: {
        hasMore: false,
        items: [
          { displayName: "Ada", membershipId: "m-1", membershipKind: "owner", userId: "u-1" },
          { displayName: "Bob", membershipId: "m-2", membershipKind: "member", userId: "u-2" },
        ],
        page: 1,
        pageSize: 10,
        total: 2,
      },
      seatAssignments: [{ assignedAt: "2026-01-01T00:00:00Z", seatNo: 1, userId: "u-1" }],
    });
    const view = renderPage({ port, ...FULL_SEAT_ACCESS });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();
    });
    // The bound organization's header stays: it tells the seat manager which
    // organization the summary and directory below belong to.
    expect(view.container.querySelector("[data-team-plan-header]")?.textContent).toContain("Acme");
    expect(view.container.querySelector("[data-team-seat-directory]")).not.toBeNull();
    expect(view.container.querySelector("[data-team-seat-policy]")).not.toBeNull();
    expect(await screen.findByText("Team Pro")).toBeInTheDocument();
    expect(view.container.querySelector('[data-seat-state="active"]')).not.toBeNull();
    expect(view.container.querySelector('[data-seat-state="unassigned"]')).not.toBeNull();
  });

  it("keeps the seat roster, directory and policy off when the host grants no seat capability", async () => {
    const { port } = createFakePort({
      overview: {
        autoAssignSeat: true,
        expiresAt: "2026-12-31T00:00:00Z",
        hasSubscription: true,
        organizationId: "org-1",
        planName: "Team Pro",
        seatPolicy: "strict",
        seatsAvailable: 1,
        seatsPurchased: 3,
        seatsUsed: 2,
      },
      seatAssignments: [{ assignedAt: "2026-01-01T00:00:00Z", seatNo: 1, userId: "u-1" }],
    });
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
    await waitFor(() => {
      expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();
    });

    expect(view.container.querySelector("[data-team-seat-directory]")).toBeNull();
    expect(view.container.querySelector("[data-team-seat-policy]")).toBeNull();
    expect(port.listSeatAssignments).not.toHaveBeenCalled();
    expect(port.listRosterPage).not.toHaveBeenCalled();
  });

  // The auto-assign switch only records an intent. Without this action an
  // organization that bought seats and left the switch on keeps showing them as
  // available forever, so the surface must offer to fill them and must actually
  // call the port when asked.
  it("fills the free seats of an owner's subscription through the port", async () => {
    const { port } = createFakePort({
      overview: {
        autoAssignSeat: true,
        expiresAt: "2026-12-31T00:00:00Z",
        hasSubscription: true,
        organizationId: "org-1",
        planName: "Team Pro",
        seatPolicy: "strict",
        seatsAvailable: 2,
        seatsPurchased: 3,
        seatsUsed: 1,
      },
      roster: {
        hasMore: false,
        items: [
          { displayName: "Ada", membershipId: "m-1", membershipKind: "owner", userId: "u-1" },
        ],
        page: 1,
        pageSize: 10,
        total: 1,
      },
      seatAssignments: [{ assignedAt: "2026-01-01T00:00:00Z", seatNo: 1, userId: "u-1" }],
    });
    const view = renderPage({ port, ...FULL_SEAT_ACCESS });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();
      expect(view.container.querySelector("[data-team-seat-policy]")).not.toBeNull();
    });    // A subscription with unassigned purchased seats offers the fill action.
    await waitFor(() => {
      expect(view.container.querySelector("[data-team-seat-allocate]")).not.toBeNull();
    });
    const fillButton = view.container.querySelector<HTMLButtonElement>(
      "[data-team-seat-allocate-action]",
    );
    expect(fillButton).not.toBeNull();
    fireEvent.click(fillButton!);

    await waitFor(() => {
      expect(port.allocateSeats).toHaveBeenCalledTimes(1);
    });
  });

  it("hides the fill-seats action when no purchased seat is free", async () => {
    const { port } = createFakePort({
      overview: {
        autoAssignSeat: true,
        expiresAt: "2026-12-31T00:00:00Z",
        hasSubscription: true,
        organizationId: "org-1",
        planName: "Team Pro",
        seatPolicy: "strict",
        // Fully licensed: nothing to fill, so no action is offered.
        seatsAvailable: 0,
        seatsPurchased: 2,
        seatsUsed: 2,
      },
      roster: {
        hasMore: false,
        items: [
          { displayName: "Ada", membershipId: "m-1", membershipKind: "owner", userId: "u-1" },
        ],
        page: 1,
        pageSize: 10,
        total: 1,
      },
      seatAssignments: [
        { assignedAt: "2026-01-01T00:00:00Z", seatNo: 1, userId: "u-1" },
      ],
    });
    const view = renderPage({ port, ...FULL_SEAT_ACCESS });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-seat-policy]")).not.toBeNull();
    });
    expect(view.container.querySelector("[data-team-seat-allocate]")).toBeNull();
  });

  it("hides seat management from a plain organization member", async () => {
    const { port } = createFakePort({
      overview: {
        autoAssignSeat: false,
        hasSubscription: true,
        organizationId: "org-1",
        seatPolicy: "strict",
        seatsAvailable: 1,
        seatsPurchased: 3,
        seatsUsed: 2,
      },
      owner: false,
    });
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();
    });
    expect(view.container.querySelector("[data-team-seat-directory]")).toBeNull();
    expect(view.container.querySelector("[data-team-seat-policy]")).toBeNull();
  });

  it("resolves a platform-scoped session's organization at purchase time", async () => {
    const memberships: SdkworkTeamOwnMembership[] = [
      { isPrimary: true, organizationId: "0", status: "active" },
      { isPrimary: false, organizationId: TEAM_ORGANIZATION_ID, role: "owner", status: "active" },
    ];
    const options: FakePortOptions = {
      memberships,
      overview: personalOverview,
      overviewError: new SdkworkTeamSubscriptionError(
        "organization_scope_required",
        "team operations require an organization-scoped session",
        403,
      ),
      onSwitched: () => {
        options.overviewError = undefined;
        options.overview = { ...personalOverview, organizationId: TEAM_ORGANIZATION_ID };
      },
    };
    const { port, switchOrganization, startCheckout } = createFakePort(options);
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    // The platform-scoped page keeps selling: plans render without an up-front
    // "no organization" display, and no organization list is shown up front.
    await waitFor(() => {
      expect(view.container.querySelector('[data-team-plan-error="organization_scope_required"]'))
        .not.toBeNull();
    });
    expect(view.container.querySelectorAll("[data-team-organization-option]")).toHaveLength(0);
    expect(view.container.querySelector("[data-team-plan-header]")).toBeNull();
    expect(screen.queryByText("所属组织")).toBeNull();
    expect(screen.queryByText("未选择组织")).toBeNull();
    fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));
    


    // Exactly one organization means no question is asked: the session is
    // re-scoped and the order is created by the purchase itself.
    await waitFor(() => {
      expect(switchOrganization).toHaveBeenCalledWith(TEAM_ORGANIZATION_ID);
    });
    expect(view.container.querySelector("[data-team-organization-confirmation]")).toBeNull();
    // The platform organization ("0") is never offered as a billing target.
    expect(
      view.container.querySelector('[data-team-organization-option="0"]'),
    ).toBeNull();
  });

  it("keeps selling to an account that belongs to no team organization", async () => {
    const { port, startCheckout } = createFakePort({
      memberships: [{ isPrimary: true, organizationId: "0", status: "active" }],
      overview: personalOverview,
      overviewError: new SdkworkTeamSubscriptionError(
        "organization_scope_required",
        "team operations require an organization-scoped session",
        403,
      ),
    });
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(
        view.container.querySelector('[data-team-plan-error="organization_scope_required"]'),
      ).not.toBeNull();
    });
    // The page makes no up-front organization judgment: the plans stay purchasable
    // with no "no organization" notice or header.
    expect(view.container.querySelector("[data-team-plan-cards]")).not.toBeNull();
    expect(view.container.querySelector("[data-team-plan-header]")).toBeNull();
    expect(screen.queryByText("未选择组织")).toBeNull();
    expect(screen.queryByText("当前账号不属于任何团队组织，完成企业认证后即可购买。")).toBeNull();

    // The buyer learns about the missing organization only when they place the
    // order; the purchase step routes them into enterprise certification.
    fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));
    await waitFor(() => {
      expect(
        view.container.querySelector("[data-team-organization-confirmation]"),
      ).not.toBeNull();
    });
    expect(startCheckout).not.toHaveBeenCalled();
  });

  it("offers the team plans to an account without an organization", async () => {
    // A platform-scoped session answers 200 with an empty organizationId, so the
    // catalog can sell team seats before an organization exists.
    const { port, startCheckout } = createFakePort({
      memberships: [{ isPrimary: true, organizationId: "0", status: "active" }],
      overview: { ...personalOverview, organizationId: "" },
    });
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-plan-cards]")).not.toBeNull();
    });
    // No organization is announced up front; the order step makes the judgment.
    expect(view.container.querySelector("[data-team-plan-header]")).toBeNull();
    expect(screen.queryByText("所属组织")).toBeNull();
    expect(screen.queryByText("未选择组织")).toBeNull();
    // No organization scope, no seat directory.
    expect(view.container.querySelector("[data-team-seat-directory]")).toBeNull();
    expect(view.container.querySelector("[data-team-organization-bind]")).toBeNull();

    fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));
    // The purchase no longer creates an organization-less order: it asks the
    // buyer to certify a company first, because an organization-billed
    // subscription needs an organization to bill.
    await waitFor(() => {
      expect(
        view.container.querySelector("[data-team-organization-confirmation]"),
      ).not.toBeNull();
    });
    expect(startCheckout).not.toHaveBeenCalled();
  });

  it("renders the organization bind step for a paid-but-unbound team subscription", async () => {
    const unboundOverview: SdkworkTeamSubscriptionOverview = {
      autoAssignSeat: true,
      hasSubscription: true,
      organizationBindingStatus: "unbound",
      organizationId: "",
      planName: "Team Pro",
      seatPolicy: "strict",
      seatsAvailable: 5,
      seatsPurchased: 5,
      seatsUsed: 0,
    };
    const bindError = new SdkworkTeamSubscriptionError(
      "team_organization_already_subscribed",
      "team_organization_already_subscribed: the organization already has an active team subscription",
      409,
    );
    const { port } = createFakePort({
      bindError,
      boundOverview: {
        ...unboundOverview,
        organizationBindingStatus: "bound",
        organizationId: TEAM_ORGANIZATION_ID,
      },
      memberships: [
        { isPrimary: true, organizationId: "0", status: "active" },
        { isPrimary: false, organizationId: TEAM_ORGANIZATION_ID, role: "owner", status: "active" },
      ],
      overview: unboundOverview,
    });
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-organization-bind]")).not.toBeNull();
    });
    // The unbound state never offers the organization-scoped seat directory.
    expect(view.container.querySelector("[data-team-seat-directory]")).toBeNull();
    expect(view.container.querySelector("[data-team-seat-policy]")).toBeNull();
    // A second purchase is not offered while one unbound subscription exists.
    expect(view.container.querySelector("[data-team-plan-cards]")).toBeNull();

    const option = view.container.querySelector(
      `[data-team-organization-bind-option="${TEAM_ORGANIZATION_ID}"]`,
    );
    expect(option).not.toBeNull();
    expect(option?.getAttribute("data-team-organization-bind-eligible")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: /绑定到此组织/u }));

    await waitFor(() => {
      expect(port.bindOrganization).toHaveBeenCalledWith(TEAM_ORGANIZATION_ID);
    });
    await waitFor(() => {
      expect(view.container.querySelector(
        '[data-team-organization-bind-error="team_organization_already_subscribed"]',
      )).not.toBeNull();
    });
  });

  it("marks an organization the caller cannot manage as ineligible", async () => {
    const { port } = createFakePort({
      memberships: [
        { isPrimary: false, organizationId: TEAM_ORGANIZATION_ID, role: "member", status: "active" },
      ],
      overview: {
        autoAssignSeat: true,
        hasSubscription: true,
        organizationBindingStatus: "unbound",
        organizationId: "",
        seatPolicy: "strict",
        seatsAvailable: 2,
        seatsPurchased: 2,
        seatsUsed: 0,
      },
    });
    const view = renderPage({ port });

    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    await waitFor(() => {
      expect(view.container.querySelector("[data-team-organization-bind]")).not.toBeNull();
    });
    const option = view.container.querySelector(
      `[data-team-organization-bind-option="${TEAM_ORGANIZATION_ID}"]`,
    );
    expect(option?.getAttribute("data-team-organization-bind-eligible")).toBe("false");
  });

  it("asks for a fresh sign-in when the platform cannot switch the session", async () => {
    const onLoginRequired = vi.fn();
    const { port, switchOrganization } = createFakePort({
      memberships: [
        { isPrimary: true, organizationId: "0", status: "active" },
        { isPrimary: false, organizationId: TEAM_ORGANIZATION_ID, role: "admin", status: "active" },
      ],
      overview: personalOverview,
      overviewError: new SdkworkTeamSubscriptionError(
        "organization_scope_required",
        "team operations require an organization-scoped session",
        403,
      ),
      switchError: new SdkworkTeamSubscriptionError(
        "organization_sign_in_required",
        "login continuation required",
        400,
      ),
    });
    const view = renderPage({ port }, onLoginRequired);
    fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));

    // Exactly one organization, so the purchase re-scopes the session itself;
    // the platform cannot switch without a fresh sign-in, and that surfaces
    // through the checkout confirmation step.
    fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));

    await waitFor(() => {
      expect(switchOrganization).toHaveBeenCalledWith(TEAM_ORGANIZATION_ID);
    });
    // The step keeps the buyer in place and offers the sign-in it needs.
    await waitFor(() => {
      expect(
        view.container.querySelector("[data-team-organization-confirmation]"),
      ).not.toBeNull();
    });
    fireEvent.click(screen.getByRole("button", { name: /登录/u }));
    expect(onLoginRequired).toHaveBeenCalledTimes(1);
  });

  /**
   * Billing organization is decided at purchase time, in three states:
   * one organization goes straight to payment, several ask once, and none routes
   * into enterprise certification. These cases pin the state each buyer sees, so
   * the page can never regress into a permanent organization switcher.
   */
  describe("billing organization at purchase time", () => {
    it("pays immediately when the account belongs to exactly one organization", async () => {
      const { port, startCheckout } = createFakePort({
        overview: { ...personalOverview, organizationId: TEAM_ORGANIZATION_ID },
        memberships: [
          {
            isPrimary: true,
            organizationId: TEAM_ORGANIZATION_ID,
            role: "owner",
            status: "active",
          },
        ],
      });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));

      // No question is asked: the order is created and payment opens.
      await waitFor(() => {
        expect(startCheckout).toHaveBeenCalledTimes(1);
      });
      expect(view.container.querySelector("[data-team-organization-confirmation]")).toBeNull();
      await waitFor(() => {
        expect(openedCheckoutPlanId(view)).toBe("order-9");
      });
    });

    it("asks which organization pays when the account belongs to several", async () => {
      const { port, startCheckout } = createFakePort({
        overview: { ...personalOverview, organizationId: "org-current" },
        memberships: [
          { isPrimary: true, organizationId: "org-current", role: "owner", status: "active" },
          { isPrimary: false, organizationId: "org-second", role: "admin", status: "active" },
        ],
      });
      const onSwitched: string[] = [];
      port.switchOrganization = vi.fn(async (organizationId: string) => {
        onSwitched.push(organizationId);
      });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));

      const modal = await waitFor(() => {
        const found = view.container.querySelector("[data-team-organization-confirmation]");
        expect(found).not.toBeNull();
        return found as HTMLElement;
      });
      // Nothing is billed before the buyer answers.
      expect(startCheckout).not.toHaveBeenCalled();
      expect(modal.getAttribute("data-team-organization-count")).toBe("2");

      // The current session organization is preselected, so one tap confirms.
      expect(
        modal.querySelector('[data-team-organization-selected="true"]'),
      ).not.toBeNull();
      fireEvent.click(screen.getByRole("button", { name: /去支付/u }));

      await waitFor(() => {
        expect(startCheckout).toHaveBeenCalledTimes(1);
      });
      expect(onSwitched).toEqual([]);
      await waitFor(() => {
        expect(openedCheckoutPlanId(view)).toBe("order-9");
      });
    });

    it("switches the session before billing a different organization", async () => {
      const { port, startCheckout } = createFakePort({
        overview: { ...personalOverview, organizationId: "org-current" },
        memberships: [
          { isPrimary: true, organizationId: "org-current", role: "owner", status: "active" },
          { isPrimary: false, organizationId: "org-second", role: "owner", status: "active" },
        ],
      });
      const switched: string[] = [];
      port.switchOrganization = vi.fn(async (organizationId: string) => {
        switched.push(organizationId);
      });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));

      const modal = await waitFor(() => {
        const found = view.container.querySelector("[data-team-organization-confirmation]");
        expect(found).not.toBeNull();
        return found as HTMLElement;
      });
      const second = modal.querySelector(
        `button[data-team-organization-option="org-second"]`,
      );
      expect(second).not.toBeNull();
      fireEvent.click(second as HTMLElement);
      // Selecting a row only picks the payer; the explicit pay button commits
      // the choice and switches the session before creating the order.
      fireEvent.click(screen.getByRole("button", { name: /去支付/u }));

      await waitFor(() => {
        expect(startCheckout).toHaveBeenCalledTimes(1);
      });
      // The session is re-scoped before the order is created, never after.
      expect(switched).toEqual(["org-second"]);
    });

    it("routes a buyer with no organization into enterprise certification", async () => {
      const startEnterpriseCertification = vi.fn();
      const { port, startCheckout } = createFakePort({
        // A truly organization-less account: the overview carries no org scope
        // either, so no billing organization can be synthesized from it.
        overview: { ...personalOverview, organizationId: "" },
        memberships: [],
        startEnterpriseCertification,
      });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));

      const certification = await screen.findByRole("button", { name: /立即完成企业认证/u });
      expect(startCheckout).not.toHaveBeenCalled();

      fireEvent.click(certification);
      expect(startEnterpriseCertification).toHaveBeenCalledTimes(1);
      expect(startCheckout).not.toHaveBeenCalled();
      // The purchase modal closed: certification takes over the flow.
      await waitFor(() => {
        expect(view.container.querySelector("[data-team-organization-confirmation]")).toBeNull();
      });
    });

    it("cancelling the confirmation buys nothing", async () => {
      const { port, startCheckout } = createFakePort({
        overview: { ...personalOverview, organizationId: "org-current" },
        memberships: [
          { isPrimary: true, organizationId: "org-current", role: "owner", status: "active" },
          { isPrimary: false, organizationId: "org-second", role: "owner", status: "active" },
        ],
      });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /订阅 5 个席位/u }));
      await screen.findByRole("button", { name: /取消/u });
      fireEvent.click(screen.getByRole("button", { name: /取消/u }));

      await waitFor(() => {
        expect(view.container.querySelector("[data-team-organization-confirmation]")).toBeNull();
      });
      expect(startCheckout).not.toHaveBeenCalled();
    });

    it("renders no page-level organization switcher for a multi-organization buyer", async () => {
      const { port } = createFakePort({
        overview: {
          autoAssignSeat: true,
          hasSubscription: true,
          organizationId: "org-current",
          seatPolicy: "strict",
          seatsAvailable: 0,
          seatsPurchased: 3,
          seatsUsed: 0,
        },
        memberships: [
          { isPrimary: true, organizationId: "org-current", role: "owner", status: "active" },
          { isPrimary: false, organizationId: "org-second", role: "owner", status: "active" },
        ],
      });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      await waitFor(() => {
        expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();
      });
      // eslint-disable-next-line no-console
      // [data-team-organization-selector] also matches the bind step and the
      // switch-error notice, so assert on the selector's own option rows instead.
      expect(view.container.querySelectorAll("[data-team-organization-option]")).toHaveLength(0);
    });
  });

  describe("renew and upgrade the active team subscription", () => {
    const activeOverview: SdkworkTeamSubscriptionOverview = {
      autoAssignSeat: true,
      expiresAt: "2026-12-31T00:00:00Z",
      hasSubscription: true,
      organizationId: "org-1",
      planId: "plan-1",
      planName: "Team Pro",
      planRank: "1",
      seatPolicy: "strict",
      seatsAvailable: 0,
      seatsPurchased: 5,
      seatsUsed: 0,
    };

    it("renews the active subscription at its current seat count", async () => {
      const { port, startCheckout } = createFakePort({ overview: activeOverview });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /续费 \/ 升级/u }));
      fireEvent.click(await screen.findByRole("button", { name: /续费 5 个席位/u }));

      await waitFor(() => {
        expect(startCheckout).toHaveBeenCalledWith({
          action: "renew",
          packageId: "42",
          seats: 5,
        });
      });
      await waitFor(() => {
        expect(openedCheckoutPlanId(view)).toBe("order-9");
      });
    });

    it("upgrades to a higher plan at the current seat count", async () => {
      const { port, startCheckout } = createFakePort({ overview: activeOverview });
      port.listPackages = vi.fn(async () => [
        TEAM_PACKAGE,
        {
          ...TEAM_PACKAGE,
          id: "43",
          name: "Team Scale Monthly",
          planId: "plan-2",
          planName: "Team Scale",
          planRank: "2",
        },
      ]);
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /续费 \/ 升级/u }));
      fireEvent.click(await screen.findByRole("button", { name: /升级到 Team Scale/u }));

      await waitFor(() => {
        expect(startCheckout).toHaveBeenCalledWith({
          action: "upgrade",
          packageId: "43",
          seats: 5,
        });
      });
      await waitFor(() => {
        expect(openedCheckoutPlanId(view)).toBe("order-9");
      });
    });

    it("upgrades a below-minimum seat pool at its current seat count", async () => {
      const { port, startCheckout } = createFakePort({
        overview: { ...activeOverview, seatsPurchased: 4 },
      });
      port.listPackages = vi.fn(async () => [
        TEAM_PACKAGE,
        {
          ...TEAM_PACKAGE,
          id: "43",
          name: "Team Scale Annual",
          planId: "plan-2",
          planName: "Team Scale",
          planRank: "2",
          price: "3999",
          recurrenceCycle: "year",
          seatMin: "5",
          seatMax: "1000",
        },
      ]);
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /续费 \/ 升级/u }));

      const upgrade = await screen.findByRole("button", { name: /升级到 Team Scale/u });
      expect(upgrade).toBeEnabled();
      const card = view.container.querySelector('[data-team-plan-card="plan-2"]');
      expect(card).not.toBeNull();
      // The target plan's 5-seat minimum governs a new purchase only: the
      // existing subscription upgrades at its current 4 seats, and the card
      // never claims 4 is the plan's ceiling.
      expect(card?.textContent).not.toContain("已购席位数低于该套餐的最低起购数");
      expect(card?.textContent).toContain("升级到所选套餐档位，已购席位数保持不变。");
      expect(card?.querySelector("#team-seat-input-plan-2")).toHaveValue("4");
      expect(card?.textContent).not.toContain("最多");
      expect(card?.textContent).toContain("¥15,996");

      fireEvent.click(upgrade);
      await waitFor(() => {
        expect(startCheckout).toHaveBeenCalledWith({
          action: "upgrade",
          packageId: "43",
          seats: 4,
        });
      });
      await waitFor(() => {
        expect(openedCheckoutPlanId(view)).toBe("order-9");
      });
    });

    it("still applies the plan minimum to a new purchase", async () => {
      const { port, startCheckout } = createFakePort({ overview: personalOverview });
      port.listPackages = vi.fn(async () => [
        {
          ...TEAM_PACKAGE,
          id: "43",
          name: "Team Scale Annual",
          planId: "plan-2",
          planName: "Team Scale",
          planRank: "2",
          price: "3999",
          recurrenceCycle: "year",
          seatMin: "5",
          seatMax: "1000",
        },
      ]);
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      const input = await screen.findByRole("textbox", { name: /席位数/u });
      const subscribe = screen.getByRole("button", { name: /订阅 5 个席位/u });
      expect(subscribe).toBeEnabled();

      fireEvent.change(input, { target: { value: "4" } });
      expect(screen.getByRole("button", { name: /订阅 5 个席位/u })).toBeDisabled();
      expect(view.container.querySelector('[data-team-plan-card="plan-2"]')?.textContent)
        .toContain("该套餐至少购买 5 个席位。");
      expect(startCheckout).not.toHaveBeenCalled();
    });

    it("offers a way back to the overview from renew/upgrade and seat expansion", async () => {
      const { port } = createFakePort({ overview: activeOverview });
      const view = renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      fireEvent.click(await screen.findByRole("button", { name: /续费 \/ 升级/u }));
      await waitFor(() => {
        expect(view.container.querySelector("[data-team-plan-cards]")).not.toBeNull();
      });
      fireEvent.click(screen.getByRole("button", { name: /返回订阅概览/u }));
      await waitFor(() => {
        expect(view.container.querySelector("[data-team-plan-cards]")).toBeNull();
      });
      expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();

      fireEvent.click(screen.getByRole("button", { name: /购买更多席位/u }));
      await waitFor(() => {
        expect(view.container.querySelector("[data-team-plan-cards]")).not.toBeNull();
      });
      fireEvent.click(screen.getByRole("button", { name: /返回订阅概览/u }));
      await waitFor(() => {
        expect(view.container.querySelector("[data-team-plan-cards]")).toBeNull();
      });
      expect(view.container.querySelector("[data-team-subscription-summary]")).not.toBeNull();
    });

    it("offers renewal but not expansion for an expired subscription", async () => {
      const { port } = createFakePort({
        overview: { ...activeOverview, status: "expired" },
      });
      renderPage({ port });

      fireEvent.click(await screen.findByRole("tab", { name: /团队订阅/u }));
      expect(await screen.findByRole("button", { name: /续费 \/ 升级/u })).toBeTruthy();
      expect(screen.queryByRole("button", { name: /购买更多席位/u })).toBeNull();
    });
  });
});
