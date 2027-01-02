import {
  getSdkworkMembershipService,
  toSdkworkMembershipNumber,
  unwrapSdkworkMembershipPageItems,
  unwrapSdkworkMembershipResponse,
} from "@sdkwork/membership-service";
import { formatMoney } from "@sdkwork/utils/money";
import { mapProgramContact, type SdkworkProgramContact } from "../program-contact";

/** One tier of the private board program (cap + joined count). */
export interface SdkworkBoardProgramTier {
  planRank: number;
  maxMembers: number;
  memberCount: number;
  purchasable: boolean;
}

/** Public private-board program projection. */
export interface SdkworkBoardProgram {
  enabled: boolean;
  tiers: SdkworkBoardProgramTier[];
  contact: SdkworkProgramContact;
}

/** One sellable private board package. */
export interface SdkworkBoardPackage {
  id: string;
  numericId: number;
  name: string;
  description?: string;
  price: string;
  originalPrice?: string;
  giftQuotaAmount: number;
  durationDays: number;
  recurrenceCycle?: string;
  recommended: boolean;
  tags: string[];
  planRank: number;
}

/** A display benefit of the private board tier. */
export interface SdkworkBoardBenefit {
  key: string;
  name: string;
  displayValue: string;
}

export interface SdkworkBoardPackageGroup {
  id: number;
  name: string;
  description?: string;
  durationDays: number;
  sortWeight: number;
  packages: SdkworkBoardPackage[];
}

export interface SdkworkBoardCatalog {
  program: SdkworkBoardProgram;
  groups: SdkworkBoardPackageGroup[];
  benefitsByRank: Readonly<Record<number, readonly SdkworkBoardBenefit[]>>;
}

export interface SdkworkBoardPackageSelection {
  packageId: string;
  packageNumericId: number;
  name: string;
  priceLabel: string;
  originalPriceLabel?: string;
  periodLabel: string;
  durationDays: number;
  membershipTierKey: string;
}

const BOARD_PAGE_SIZE = 100;

function readText(value: unknown): string | undefined {
  return typeof value === "string" && value.trim() ? value : undefined;
}

function mapProgramTier(value: unknown): SdkworkBoardProgramTier | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const planRank = toSdkworkMembershipNumber(record.planRank);
  if (planRank <= 0) {
    return null;
  }
  return {
    planRank,
    maxMembers: toSdkworkMembershipNumber(record.maxMembers),
    memberCount: toSdkworkMembershipNumber(record.memberCount),
    purchasable: record.purchasable === true,
  };
}

function mapProgram(value: unknown): SdkworkBoardProgram | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  return {
    enabled: record.enabled === true,
    tiers: Array.isArray(record.tiers)
      ? record.tiers
        .map(mapProgramTier)
        .filter((tier): tier is SdkworkBoardProgramTier => tier !== null)
      : [],
    contact: mapProgramContact(record.contact),
  };
}

function mapBenefit(value: unknown): SdkworkBoardBenefit | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const key = readText(record.benefitKey);
  if (!key) {
    return null;
  }
  return {
    key,
    name: readText(record.name) ?? key,
    displayValue: readText(record.displayValue) ?? "",
  };
}

function mapPackage(value: unknown): SdkworkBoardPackage | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const id = readText(record.id);
  if (!id) {
    return null;
  }
  const description = readText(record.description);
  const originalPrice = readText(record.originalPrice);
  const recurrenceCycle = readText(record.recurrenceCycle ?? undefined);
  return {
    id,
    numericId: toSdkworkMembershipNumber(record.id),
    name: readText(record.planName) ?? readText(record.name) ?? id,
    ...(description ? { description } : {}),
    price: readText(record.price) ?? "0",
    ...(originalPrice ? { originalPrice } : {}),
    giftQuotaAmount: toSdkworkMembershipNumber(record.giftQuotaAmount),
    durationDays: toSdkworkMembershipNumber(record.durationDays, 365),
    ...(recurrenceCycle ? { recurrenceCycle } : {}),
    recommended: record.recommended === true,
    tags: Array.isArray(record.tags)
      ? record.tags.filter((tag): tag is string => typeof tag === "string")
      : [],
    planRank: toSdkworkMembershipNumber(record.planRank),
  };
}

function mapGroup(value: unknown): SdkworkBoardPackageGroup | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const packages = Array.isArray(record.packages)
    ? record.packages.map(mapPackage).filter((item): item is SdkworkBoardPackage => item !== null)
    : [];
  if (packages.length === 0) {
    return null;
  }
  const description = readText(record.description);
  return {
    id: toSdkworkMembershipNumber(record.id),
    name: readText(record.name) ?? "",
    ...(description ? { description } : {}),
    durationDays: toSdkworkMembershipNumber(record.durationDays, 365),
    sortWeight: toSdkworkMembershipNumber(record.sortWeight),
    packages: [...packages].sort(
      (left, right) => left.planRank - right.planRank || left.numericId - right.numericId,
    ),
  };
}

/** Read the private board program switch and tier caps. */
export async function loadSdkworkBoardProgram(): Promise<SdkworkBoardProgram | null> {
  try {
    const service = getSdkworkMembershipService();
    const payload = await service.memberships.programs.retrieve("board");
    return mapProgram(unwrapSdkworkMembershipResponse<unknown>(payload));
  } catch {
    return null;
  }
}

async function loadBenefitsByRank(
  service: ReturnType<typeof getSdkworkMembershipService>,
  ranks: readonly number[],
): Promise<Readonly<Record<number, readonly SdkworkBoardBenefit[]>>> {
  const entries = await Promise.all(
    ranks.map(async (rank) => {
      try {
        const payload = await service.memberships.benefits.list({
          page: 1,
          pageSize: 20,
          planId: String(rank),
        });
        // The app benefits endpoint is keyed by plan rank, and other catalog
        // audiences also use rank values in this range. Never let a rank
        // collision render investment or compute benefits on a board card.
        const benefits = unwrapSdkworkMembershipPageItems<unknown>(payload)
          .map(mapBenefit)
          .filter((benefit): benefit is SdkworkBoardBenefit => benefit !== null)
          .filter((benefit) => benefit.key.startsWith("private_board_"));
        return [rank, benefits] as const;
      } catch {
        return [rank, [] as SdkworkBoardBenefit[]] as const;
      }
    }),
  );
  return Object.fromEntries(entries);
}

/** Load the private board catalog: program, packages, and tier benefits. */
export async function loadSdkworkBoardCatalog(): Promise<SdkworkBoardCatalog | null> {
  try {
    const service = getSdkworkMembershipService();
    const [programPayload, groupsPayload] = await Promise.all([
      service.memberships.programs.retrieve("board"),
      service.memberships.packageGroups.list({
        page: 1,
        pageSize: BOARD_PAGE_SIZE,
        category: "community",
        audience: "board",
      }),
    ]);
    const program = mapProgram(unwrapSdkworkMembershipResponse<unknown>(programPayload));
    if (!program) {
      return null;
    }
    const groups = unwrapSdkworkMembershipPageItems<unknown>(groupsPayload)
      .map(mapGroup)
      .filter((group): group is SdkworkBoardPackageGroup => group !== null)
      .sort((left, right) => left.sortWeight - right.sortWeight || left.id - right.id);
    const ranks = [...new Set(groups.flatMap((group) => group.packages.map((pkg) => pkg.planRank)))]
      .filter((rank) => rank > 0);
    const benefitsByRank = await loadBenefitsByRank(service, ranks);
    return { program, groups, benefitsByRank };
  } catch {
    return null;
  }
}

/** Checkout tier key for a private board package. */
export function resolveBoardMembershipTierKey(planRank: number): string {
  return `board-${planRank > 0 ? planRank : "tier"}`;
}

export function formatBoardPackagePrice(price: string, locale: string): string {
  const amount = Number(price);
  if (!Number.isFinite(amount)) {
    return price;
  }
  return (
    formatMoney(amount, {
      currency: "CNY",
      locale,
      mode: "symbol",
      minFractionDigits: 0,
      maxFractionDigits: 2,
    }) ?? price
  );
}
