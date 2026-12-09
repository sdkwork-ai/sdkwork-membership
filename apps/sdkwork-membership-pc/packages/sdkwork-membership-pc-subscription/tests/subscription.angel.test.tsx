import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { configureSdkworkMembershipAppServiceProvider } from "@sdkwork/membership-service";
import { SdkworkThemeProvider } from "@sdkwork/ui-pc-react/theme";

import { SdkworkAngelSubscriptionSurface } from "../src/angel";
import {
  SdkworkSubscriptionCatalogPage,
  createSdkworkSubscriptionCatalogController,
} from "../src";
import { SdkworkSubscriptionAudienceTabs } from "../src/team/team-audience-tabs";

const TIERS = [
  { planRank: 10, maxMembers: 100, memberCount: 40, purchasable: true },
  { planRank: 11, maxMembers: 50, memberCount: 18, purchasable: true },
];

const PROGRAM = {
  enabled: true,
  tiers: TIERS,
  contact: { wecomId: 'sdkwork-angel' },
};

function angelPackage(rank: number, overrides: Record<string, unknown>) {
  return {
    audience: "angel",
    category: "investment",
    durationDays: "1095",
    packageGroupId: "703",
    pointAmount: "0",
    priceUnit: "package",
    recommended: false,
    seatMax: "1",
    seatMin: "1",
    seatPointsAmount: "0",
    ...overrides,
    planRank: String(rank),
  };
}

const ANGEL_GROUP = {
  audience: "angel",
  billingCycle: "once",
  category: "investment",
  description: "按等级一次性购买，至对应轮次退出",
  durationDays: "1825",
  id: "703",
  name: "天使会员",
  packages: [
    angelPackage(10, {
      description: "可在 A 轮退出（非强制），无下一轮跟投资格，不赠送额度。",
      giftQuotaAmount: "0",
      id: "717",
      name: "普通天使会员",
      originalPrice: "12800",
      planId: "plan-angel-observer",
      planName: "普通天使会员",
      price: "12800",
      recurrenceCycle: "once",
      sortWeight: "717",
      tags: ["angel", "standard", "exit-a"],
    }),
    angelPackage(11, {
      description: "可在 B 轮退出（非强制），公司优先回购权，赠送 20,000 额度。",
      giftQuotaAmount: "20000",
      id: "718",
      name: "黄金天使会员",
      originalPrice: "49800",
      planId: "plan-angel-lead",
      planName: "黄金天使会员",
      price: "49800",
      recommended: true,
      recurrenceCycle: "once",
      sortWeight: "718",
      tags: ["angel", "gold", "exit-b"],
    }),
  ],
  sortWeight: "703",
};

const BENEFITS_BY_RANK: Record<string, unknown[]> = {
  "10": [
    { benefitKey: "angel_exit_round", displayValue: "A", id: "1", name: "退出轮次" },
    { benefitKey: "angel_next_round_co_invest", displayValue: "none", id: "2", name: "下一轮跟投资格" },
    { benefitKey: "angel_priority_repurchase", displayValue: "none", id: "3", name: "公司优先回购权" },
  ],
  "11": [
    { benefitKey: "angel_exit_round", displayValue: "B", id: "4", name: "退出轮次" },
    { benefitKey: "angel_next_round_co_invest", displayValue: "none", id: "5", name: "下一轮跟投资格" },
    { benefitKey: "angel_priority_repurchase", displayValue: "included", id: "6", name: "公司优先回购权" },
  ],
};

function configureAngelService(program: typeof PROGRAM = PROGRAM) {
  const list = vi.fn().mockResolvedValue({
    items: [ANGEL_GROUP],
    pageInfo: { mode: "offset", page: 1, pageSize: 100, total: 1 },
  });
  const retrieve = vi.fn().mockResolvedValue(program);
  const benefitsList = vi.fn().mockImplementation(({ planId }: { planId?: string }) => ({
    items: BENEFITS_BY_RANK[planId ?? ""] ?? [],
    pageInfo: { mode: "offset", page: 1, pageSize: 20, total: 0 },
  }));
  configureSdkworkMembershipAppServiceProvider((() => ({
    memberships: {
      programs: { retrieve },
      packageGroups: { list },
      benefits: { list: benefitsList },
    },
  })) as never);
}

const translate = (key: string, defaultValue?: string) => defaultValue || key;

afterEach(() => {
  configureSdkworkMembershipAppServiceProvider(null);
});

describe("sdkwork-membership-pc-subscription angel surface", () => {
  it("renders every tier with its rights, cap, and gifted quota", async () => {
    configureAngelService();
    const onSelectPackage = vi.fn();

    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkAngelSubscriptionSurface
          onSelectPackage={onSelectPackage}
          program={PROGRAM}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    expect(await screen.findByText("普通天使会员")).toBeInTheDocument();
    expect(screen.getByText("黄金天使会员")).toBeInTheDocument();
    // Per-tier caps: Standard 100-40, Gold 50-18.
    expect(screen.getByText("剩余名额 60")).toBeInTheDocument();
    expect(screen.getByText("剩余名额 32")).toBeInTheDocument();
    // Rights come from the plan benefits, not hardcoded copy.
    expect(screen.getAllByText("可在 A 轮退出").length).toBeGreaterThan(0);
    expect(screen.getAllByText("可在 B 轮退出").length).toBeGreaterThan(0);
    expect(screen.getAllByText("无下一轮跟投资格").length).toBeGreaterThan(0);
    expect(screen.getByText("公司优先回购权")).toBeInTheDocument();
    // Gifted quota is the plan gift, not the per-seat point amount.
    expect(screen.getByText("赠送平台 AI 额度 20,000")).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("button", { name: "立即购买" })[0]!);

    expect(onSelectPackage).toHaveBeenCalledWith(
      expect.objectContaining({
        packageId: "717",
        packageNumericId: 717,
        membershipTierKey: "angel-10",
      }),
    );
  });

  it("disables only the tier whose own cap is reached", async () => {
    const soldOutProgram = {
      enabled: true,
      contact: { wecomId: 'sdkwork-angel' },
      tiers: [
        { planRank: 10, maxMembers: 100, memberCount: 100, purchasable: false },
        { planRank: 11, maxMembers: 50, memberCount: 18, purchasable: true },
      ],
    };
    configureAngelService(soldOutProgram);

    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkAngelSubscriptionSurface
          onSelectPackage={vi.fn()}
          program={soldOutProgram}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText("部分等级名额已满")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "名额已满" })).toBeDisabled();
      // The other tier stays purchasable.
      expect(screen.getByRole("button", { name: "立即购买" })).toBeEnabled();
    });
  });
});

describe("sdkwork-membership-pc-subscription audience tabs", () => {
  it("renders personal, team, and angel tabs when all three audiences are available", () => {
    const onChange = vi.fn();

    render(
      <SdkworkSubscriptionAudienceTabs
        active="personal"
        audiences={["personal", "team", "angel"]}
        onChange={onChange}
        translate={translate}
      />,
    );

    expect(screen.getByRole("tab", { name: "个人订阅" })).toBeInTheDocument();
    expect(screen.getByRole("tab", { name: "团队订阅" })).toBeInTheDocument();

    const angelTab = screen.getByRole("tab", { name: "天使会员" });
    fireEvent.click(angelTab);

    expect(onChange).toHaveBeenCalledWith("angel");
  });
});

describe("sdkwork-membership-pc-subscription catalog page angel tab", () => {
  it("shows the three tabs and opens the angel catalog from the page", async () => {
    configureAngelService();
    const controller = createSdkworkSubscriptionCatalogController({
      service: {
        getCatalog: async () => ({
          benefitsByRank: {},
          billingCycles: [{ label: "月度" }],
          comparisonCategories: [],
          memberSummary: null,
          packageGroupIds: [],
          packageGroups: [],
          plans: [],
        }),
      },
    });

    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkSubscriptionCatalogPage
          angel={{ translate }}
          catalogController={controller}
          components={{
            checkoutModal: () => null,
            pointsDetailsModal: () => null,
            pointsPurchaseModal: () => null,
            redeemModal: () => null,
          } as never}
          team={{ port: {} as never, translate }}
        />
      </SdkworkThemeProvider>,
    );

    const angelTab = await screen.findByRole("tab", { name: "天使会员" });
    expect(screen.getAllByRole("tab")).toHaveLength(3);

    fireEvent.click(angelTab);

    expect(await screen.findByText("普通天使会员")).toBeInTheDocument();
    expect(screen.getByText("剩余名额 60")).toBeInTheDocument();
  });
});
