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

const PROGRAM = {
  enabled: true,
  maxMembers: 100,
  memberCount: 40,
  purchasable: true,
};

const ANGEL_GROUP = {
  audience: "angel",
  billingCycle: "year",
  category: "investment",
  description: "按年续费，持续保有出资资格",
  durationDays: "365",
  id: "701",
  name: "天使年度会员",
  packages: [
    {
      audience: "angel",
      category: "investment",
      description: "天使投资人出资资格，按年续费。",
      durationDays: "365",
      id: "711",
      name: "天使会员·启航 - 年度",
      originalPrice: "12800",
      packageGroupId: "701",
      planId: "plan-angel-observer",
      planName: "天使会员·启航",
      planRank: "10",
      pointAmount: "0",
      price: "9800",
      priceUnit: "package",
      recurrenceCycle: "year",
      recommended: false,
      seatMax: "1",
      seatMin: "1",
      seatPointsAmount: "0",
      sortWeight: "711",
      tags: ["angel", "annual"],
    },
  ],
  sortWeight: "701",
};

function configureAngelService(program: typeof PROGRAM = PROGRAM) {
  const list = vi.fn().mockResolvedValue({
    items: [ANGEL_GROUP],
    pageInfo: { mode: "offset", page: 1, pageSize: 100, total: 1 },
  });
  const retrieve = vi.fn().mockResolvedValue(program);
  configureSdkworkMembershipAppServiceProvider((() => ({
    memberships: {
      angelProgram: { retrieve },
      packageGroups: { list },
    },
  })) as never);
}

const translate = (key: string, defaultValue?: string) => defaultValue || key;

afterEach(() => {
  configureSdkworkMembershipAppServiceProvider(null);
});

describe("sdkwork-membership-pc-subscription angel surface", () => {
  it("renders the angel package, remaining places, and starts checkout", async () => {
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

    expect(await screen.findByText("天使会员·启航")).toBeInTheDocument();
    expect(screen.getByText("剩余名额 60")).toBeInTheDocument();
    expect(screen.getByText(/9,800/)).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "立即购买" }));

    expect(onSelectPackage).toHaveBeenCalledWith(
      expect.objectContaining({
        packageId: "711",
        packageNumericId: 711,
        membershipTierKey: "angel-10",
      }),
    );
  });

  it("disables every package when the headcount cap is reached", async () => {
    configureAngelService({ ...PROGRAM, purchasable: false, memberCount: 100 });

    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkAngelSubscriptionSurface
          onSelectPackage={vi.fn()}
          program={{ ...PROGRAM, purchasable: false, memberCount: 100 }}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    await waitFor(() => {
      expect(screen.getByText("本期名额已满")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "名额已满" })).toBeDisabled();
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

    expect(await screen.findByText("天使会员·启航")).toBeInTheDocument();
    expect(screen.getByText("剩余名额 60")).toBeInTheDocument();
  });
});
