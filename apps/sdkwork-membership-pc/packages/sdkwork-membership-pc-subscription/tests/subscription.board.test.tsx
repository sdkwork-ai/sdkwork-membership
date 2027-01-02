import { render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { configureSdkworkMembershipAppServiceProvider } from "@sdkwork/membership-service";
import { SdkworkThemeProvider } from "@sdkwork/ui-pc-react/theme";

import { SdkworkBoardSubscriptionSurface } from "../src/board";

const PROGRAM = {
  audience: "board",
  enabled: true,
  tiers: [{ planRank: 20, maxMembers: 50, memberCount: 12, purchasable: true }],
  contact: { wecomQrUrl: "https://example.com/qr.png", wecomId: "sdkwork-board" },
};

const BOARD_GROUP = {
  audience: "board",
  billingCycle: "once",
  category: "community",
  description: "一年期私董会社群会员",
  durationDays: "365",
  id: "801",
  name: "私董会会员",
  packages: [
    {
      audience: "board",
      category: "community",
      description: "一年期私董会会员：社群准入、闭门活动、同侪顾问与资源对接。",
      durationDays: "365",
      giftQuotaAmount: "0",
      id: "811",
      name: "私董会会员",
      packageGroupId: "801",
      planId: "plan-board",
      planName: "私董会会员",
      planRank: "20",
      pointAmount: "0",
      price: "29800",
      priceUnit: "package",
      recurrenceCycle: "once",
      recommended: true,
      seatMax: "1",
      seatMin: "1",
      seatPointsAmount: "0",
      sortWeight: "20",
      tags: ["board", "community"],
    },
  ],
  sortWeight: "30",
};

const BENEFITS = [
  { benefitKey: "private_board_community_access", displayValue: "included", id: "1", name: "可加入私董会社群" },
  { benefitKey: "private_board_closed_door", displayValue: "included", id: "2", name: "私董会闭门活动" },
  { benefitKey: "private_board_peer_advisory", displayValue: "included", id: "3", name: "同侪私董顾问" },
];

function configureBoardService(
  program: typeof PROGRAM = PROGRAM,
  groups: ReadonlyArray<typeof BOARD_GROUP> = [BOARD_GROUP],
  benefits: ReadonlyArray<(typeof BENEFITS)[number]> = BENEFITS,
) {
  const retrieve = vi.fn().mockResolvedValue(program);
  const list = vi.fn().mockResolvedValue({
    items: groups,
    pageInfo: { mode: "offset", page: 1, pageSize: 100, total: groups.length },
  });
  const benefitsList = vi.fn().mockResolvedValue({
    items: benefits,
    pageInfo: { mode: "offset", page: 1, pageSize: 20, total: benefits.length },
  });
  configureSdkworkMembershipAppServiceProvider((() => ({
    memberships: {
      programs: { retrieve },
      packageGroups: { list },
      benefits: { list: benefitsList },
    },
  })) as never);
  return { retrieve, list, benefitsList };
}

const translate = (key: string, defaultValue?: string) => defaultValue || key;

afterEach(() => {
  configureSdkworkMembershipAppServiceProvider(null);
});

describe("sdkwork-membership-pc-subscription private board surface", () => {
  it("renders the board package, benefits, cap, and enterprise WeChat contact", async () => {
    const { retrieve } = configureBoardService();
    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkBoardSubscriptionSurface
          onSelectPackage={() => undefined}
          program={PROGRAM}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    expect((await screen.findAllByText("私董会会员")).length).toBeGreaterThan(0);
    expect(await screen.findByText(/不含投资、融资/)).toBeTruthy();
    expect(await screen.findByText("可加入私董会社群")).toBeTruthy();
    expect(await screen.findByText("私董会闭门活动")).toBeTruthy();
    expect(await screen.findByText("剩余名额 38")).toBeTruthy();
    expect(await screen.findByText("添加企业微信，直接联系")).toBeTruthy();
    expect(await screen.findByText("sdkwork-board")).toBeTruthy();
    expect(retrieve).toHaveBeenCalledWith("board");
  });

  it("filters out benefits from another audience that shares a plan rank", async () => {
    configureBoardService(PROGRAM, [BOARD_GROUP], [
      ...BENEFITS,
      { benefitKey: "angel_exit_round", displayValue: "A", id: "99", name: "可退出轮次" },
    ]);
    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkBoardSubscriptionSurface
          onSelectPackage={() => undefined}
          program={PROGRAM}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    expect(await screen.findByText("可加入私董会社群")).toBeTruthy();
    expect(screen.queryByText(/可退出轮次/)).toBeNull();
  });

  it("disables the join button when the intake is full", async () => {
    configureBoardService({
      ...PROGRAM,
      tiers: [{ planRank: 20, maxMembers: 50, memberCount: 50, purchasable: false }],
    });
    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkBoardSubscriptionSurface
          onSelectPackage={() => undefined}
          program={{
            ...PROGRAM,
            tiers: [{ planRank: 20, maxMembers: 50, memberCount: 50, purchasable: false }],
          }}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    const button = await screen.findByRole("button", { name: "名额已满" });
    expect((button as HTMLButtonElement).disabled).toBe(true);
  });
  it("renders three ordered tiers and reports only the full tier as unavailable", async () => {
    const basePackage = BOARD_GROUP.packages[0];
    const essentialPackage = {
      ...basePackage,
      id: "812",
      packageGroupId: "802",
      planId: "plan-board-essential",
      planName: "私董会·启航会员",
      planRank: "19",
      price: "9800",
      recommended: false,
      sortWeight: "10",
    };
    const visionPackage = {
      ...basePackage,
      id: "813",
      packageGroupId: "803",
      planId: "plan-board-vision",
      planName: "私董会·远见会员",
      planRank: "21",
      price: "98000",
      recommended: false,
      sortWeight: "30",
    };
    const program = {
      ...PROGRAM,
      tiers: [
        { planRank: 19, maxMembers: 150, memberCount: 10, purchasable: true },
        { planRank: 20, maxMembers: 50, memberCount: 12, purchasable: true },
        { planRank: 21, maxMembers: 20, memberCount: 20, purchasable: false },
      ],
    };
    const navigatorPackage = { ...basePackage, planName: "私董会·领航会员" };
    configureBoardService(program, [
      { ...BOARD_GROUP, id: "802", name: "私董会·启航会员", packages: [essentialPackage] },
      { ...BOARD_GROUP, id: "801", name: "私董会·领航会员", packages: [navigatorPackage] },
      { ...BOARD_GROUP, id: "803", name: "私董会·远见会员", packages: [visionPackage] },
    ]);
    render(
      <SdkworkThemeProvider defaultTheme="light">
        <SdkworkBoardSubscriptionSurface
          onSelectPackage={() => undefined}
          program={program}
          translate={translate}
        />
      </SdkworkThemeProvider>,
    );

    expect(await screen.findByText("私董会·领航会员")).toBeTruthy();
    expect(await screen.findByText("私董会·启航会员")).toBeTruthy();
    expect(await screen.findByText("私董会·远见会员")).toBeTruthy();
    expect(await screen.findByText("剩余名额 140")).toBeTruthy();
    expect(await screen.findByText("剩余名额 38")).toBeTruthy();
    expect(await screen.findByText("剩余名额 0")).toBeTruthy();
    expect(await screen.findByText("部分档位名额已满")).toBeTruthy();
    expect(screen.queryByText("本期名额已满")).toBeNull();
    const fullButton = await screen.findByRole("button", { name: "名额已满" });
    expect((fullButton as HTMLButtonElement).disabled).toBe(true);
  });

});
