import { describe, expect, it } from "vitest";
import {
  mapPackagesToPlanCards,
  mapPackagesToTierColumns,
  resolveMemberSummaryFromPlanRank,
} from "../src/subscription-catalog-mapper";

const plans = [
  { id: "plan-1", name: "Rank One", rank: "1" },
  { id: "plan-2", name: "Rank Two", rank: "2" },
  { id: "plan-3", name: "Rank Three", rank: "3" },
  { id: "plan-4", name: "Rank Four", rank: "4" },
];

const packages = [
  { id: 101, name: "One monthly", price: "10", planName: "Rank One", durationDays: 30, sortWeight: 1 },
  { id: 102, name: "Two monthly", price: "20", planName: "Rank Two", durationDays: 30, sortWeight: 2 },
  { id: 103, name: "Three monthly", price: "30", planName: "Rank Three", durationDays: 30, sortWeight: 3 },
  { id: 104, name: "Four monthly", price: "40", planName: "Rank Four", durationDays: 30, sortWeight: 4 },
];

const translate = (_key: string, defaultValue?: string): string => defaultValue ?? _key;

describe("personal plan-card lifecycle actions are rank-aware", () => {
  it("lets the current rank open a renewal instead of disabling it", () => {
    const summary = resolveMemberSummaryFromPlanRank(1);
    const cards = mapPackagesToPlanCards(packages, plans, summary, translate);
    const current = cards.find((card) => card.packageNumericId === 101);
    expect(current?.disabled).toBe(false);
    expect(current?.buttonText).toBe("续费");

    // Higher ranked plans are upgrades and stay selectable.
    expect(cards.find((card) => card.packageNumericId === 102)?.disabled).toBe(false);
  });

  it("distinguishes rank 2 and rank 3 even though both display as peak", () => {
    const summary = resolveMemberSummaryFromPlanRank(2);
    const cards = mapPackagesToPlanCards(packages, plans, summary, translate);
    // Same `peak` tier key before rank was honoured; the rank-3 card must be
    // an upgrade, not a second "current plan".
    const rankTwo = cards.find((card) => card.packageNumericId === 102);
    const rankThree = cards.find((card) => card.packageNumericId === 103);
    expect(rankTwo?.disabled).toBe(false);
    expect(rankTwo?.buttonText).toBe("续费");
    expect(rankThree?.disabled).toBe(false);
    expect(rankThree?.buttonText).not.toBe("续费");
  });

  it("disables lower ranks instead of sending a renewal the backend rejects", () => {
    const summary = resolveMemberSummaryFromPlanRank(3);
    const cards = mapPackagesToPlanCards(packages, plans, summary, translate);
    for (const lower of [101, 102]) {
      const card = cards.find((entry) => entry.packageNumericId === lower);
      expect(card?.disabled).toBe(true);
      expect(card?.buttonText).toBe("暂不支持降级");
    }
    const current = cards.find((card) => card.packageNumericId === 103);
    expect(current?.disabled).toBe(false);
    expect(current?.buttonText).toBe("续费");
    expect(cards.find((card) => card.packageNumericId === 104)?.disabled).toBe(false);

    const columns = mapPackagesToTierColumns(packages, plans, summary, translate);
    expect(columns.find((column) => column.packageNumericId === 101)?.buttonDisabled).toBe(true);
    expect(columns.find((column) => column.packageNumericId === 103)?.buttonDisabled).toBe(false);
    expect(columns.find((column) => column.packageNumericId === 103)?.buttonText).toBe("续费");
  });

  it("treats an expired (no current rank) summary as having no current plan", () => {
    const summary = resolveMemberSummaryFromPlanRank(null);
    const cards = mapPackagesToPlanCards(packages, plans, summary, translate);
    expect(cards.every((card) => !card.disabled)).toBe(true);
    expect(cards.every((card) => card.buttonText !== "续费")).toBe(true);
  });
});
