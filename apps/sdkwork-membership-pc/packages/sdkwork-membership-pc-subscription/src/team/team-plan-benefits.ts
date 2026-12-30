import {
  getSdkworkMembershipService,
  toSdkworkMembershipNumber,
  unwrapSdkworkMembershipPageItems,
} from "@sdkwork/membership-service";

/** One display benefit attached to a team plan rank. */
export interface SdkworkTeamPlanBenefit {
  key: string;
  name: string;
  displayValue?: string;
  usageLimit?: number;
}

function readText(value: unknown): string | undefined {
  return typeof value === "string" && value.trim() ? value.trim() : undefined;
}

function mapTeamPlanBenefit(value: unknown): SdkworkTeamPlanBenefit | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const key = readText(record.benefitKey);
  if (!key) {
    return null;
  }
  const displayValue = readText(record.displayValue);
  const usageLimit = toSdkworkMembershipNumber(record.usageLimit);
  return {
    key,
    name: readText(record.name) ?? key,
    ...(displayValue ? { displayValue } : {}),
    ...(usageLimit > 0 ? { usageLimit } : {}),
  };
}

/**
 * Load display benefits for every team plan rank in the catalog.
 *
 * Team ranks live outside the personal 1-4 range, so each rank is read through
 * the membership app API's `planId` filter (which matches the plan rank). A
 * failure for one rank degrades that card to its fallback feature list instead
 * of hiding the plan.
 *
 * @param ranks - unique team plan ranks in the active catalog.
 * @returns benefits keyed by plan rank.
 */
export async function loadSdkworkTeamPlanBenefitsByRank(
  ranks: readonly number[],
): Promise<Readonly<Record<number, readonly SdkworkTeamPlanBenefit[]>>> {
  const uniqueRanks = [...new Set(ranks.filter((rank) => Number.isFinite(rank) && rank > 0))];
  if (uniqueRanks.length === 0) {
    return {};
  }
  let service: ReturnType<typeof getSdkworkMembershipService>;
  try {
    service = getSdkworkMembershipService();
  } catch {
    return {};
  }
  const entries = await Promise.all(
    uniqueRanks.map(async (rank) => {
      try {
        const payload = await service.memberships.benefits.list({
          page: 1,
          pageSize: 20,
          planId: String(rank),
        });
        const benefits = unwrapSdkworkMembershipPageItems<unknown>(payload)
          .map(mapTeamPlanBenefit)
          .filter((benefit): benefit is SdkworkTeamPlanBenefit => benefit !== null);
        return [rank, benefits] as const;
      } catch {
        return [rank, [] as SdkworkTeamPlanBenefit[]] as const;
      }
    }),
  );
  return Object.fromEntries(entries);
}
