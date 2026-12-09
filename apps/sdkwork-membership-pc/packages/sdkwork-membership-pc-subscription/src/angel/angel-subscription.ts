import {
  getSdkworkMembershipService,
  toSdkworkMembershipNumber,
  unwrapSdkworkMembershipPageItems,
  unwrapSdkworkMembershipResponse,
} from "@sdkwork/membership-service";
import { formatMoney } from "@sdkwork/utils/money";
import { mapProgramContact, type SdkworkProgramContact } from "../program-contact";

/** Public projection of one angel tier's cap and joined count. */
export interface SdkworkAngelProgramTier {
  /** Plan rank the tier's packages carry. */
  planRank: number;
  /** Maximum admitted members; `0` means no cap. */
  maxMembers: number;
  memberCount: number;
  /** True only when the program is enabled and this tier has a free place. */
  purchasable: boolean;
}

/**
 * Public angel-membership program: the sale switch plus every tier's cap.
 *
 * A tier is the product (Standard / Gold / Diamond); its cap and joined count
 * are per tier, so one full tier never blocks another.
 */
export interface SdkworkAngelProgram {
  enabled: boolean;
  tiers: SdkworkAngelProgramTier[];
  contact: SdkworkProgramContact;
}

/** One sellable angel package (one tier, one-time purchase). */
export interface SdkworkAngelPackage {
  id: string;
  numericId: number;
  name: string;
  description?: string;
  price: string;
  originalPrice?: string;
  /** Platform AI quota gifted with the purchase, snapshotted from the plan. */
  giftQuotaAmount: number;
  durationDays: number;
  recurrenceCycle?: string;
  recommended: boolean;
  tags: string[];
  planRank: number;
}

/** One display right attached to a tier (exit round, co-invest, repurchase). */
export interface SdkworkAngelBenefit {
  key: string;
  name: string;
  displayValue: string;
}

/** Billing-cycle group of angel packages (one group for the tier catalog). */
export interface SdkworkAngelPackageGroup {
  id: number;
  name: string;
  description?: string;
  billingCycle?: string;
  durationDays: number;
  sortWeight: number;
  packages: SdkworkAngelPackage[];
}

export interface SdkworkAngelCatalog {
  program: SdkworkAngelProgram;
  groups: SdkworkAngelPackageGroup[];
  benefitsByRank: Readonly<Record<number, readonly SdkworkAngelBenefit[]>>;
}

/** A package the buyer picked; the host opens the shared checkout with it. */
export interface SdkworkAngelPackageSelection {
  packageId: string;
  packageNumericId: number;
  name: string;
  priceLabel: string;
  originalPriceLabel?: string;
  periodLabel: string;
  durationDays: number;
  membershipTierKey: string;
}

const ANGEL_PAGE_SIZE = 100;

function readText(value: unknown): string | undefined {
  return typeof value === "string" && value.trim() ? value : undefined;
}

function mapAngelProgramTier(value: unknown): SdkworkAngelProgramTier | null {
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

function mapAngelProgram(value: unknown): SdkworkAngelProgram | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const tiers = Array.isArray(record.tiers)
    ? record.tiers
      .map(mapAngelProgramTier)
      .filter((tier): tier is SdkworkAngelProgramTier => tier !== null)
    : [];
  return {
    enabled: record.enabled === true,
    tiers,
    contact: mapProgramContact(record.contact),
  };
}

function mapAngelBenefit(value: unknown): SdkworkAngelBenefit | null {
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

function mapAngelPackage(value: unknown): SdkworkAngelPackage | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const id = readText(record.id);
  if (!id) {
    return null;
  }
  const tags = Array.isArray(record.tags)
    ? record.tags.filter((tag): tag is string => typeof tag === "string")
    : [];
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
    tags,
    planRank: toSdkworkMembershipNumber(record.planRank),
  };
}

function mapAngelPackageGroup(value: unknown): SdkworkAngelPackageGroup | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  const packages = Array.isArray(record.packages)
    ? record.packages.map(mapAngelPackage).filter((item): item is SdkworkAngelPackage => item !== null)
    : [];
  if (packages.length === 0) {
    return null;
  }
  const description = readText(record.description);
  const billingCycle = readText(record.billingCycle ?? undefined);
  return {
    id: toSdkworkMembershipNumber(record.id),
    name: readText(record.name) ?? "",
    ...(description ? { description } : {}),
    ...(billingCycle ? { billingCycle } : {}),
    durationDays: toSdkworkMembershipNumber(record.durationDays, 365),
    sortWeight: toSdkworkMembershipNumber(record.sortWeight),
    packages: [...packages].sort(
      (left, right) => left.planRank - right.planRank || left.numericId - right.numericId,
    ),
  };
}

/**
 * Read the angel program switch and tier caps for the purchase surface.
 *
 * Returns `null` when the host backend does not expose the program yet, which
 * keeps the angel tab hidden instead of failing the whole catalog page.
 */
export async function loadSdkworkAngelProgram(): Promise<SdkworkAngelProgram | null> {
  try {
    const service = getSdkworkMembershipService();
    const payload = await service.memberships.programs.retrieve("angel");
    return mapAngelProgram(unwrapSdkworkMembershipResponse<unknown>(payload));
  } catch {
    return null;
  }
}

async function loadAngelBenefitsByRank(
  service: ReturnType<typeof getSdkworkMembershipService>,
  ranks: readonly number[],
): Promise<Readonly<Record<number, readonly SdkworkAngelBenefit[]>>> {
  const entries = await Promise.all(
    ranks.map(async (rank) => {
      try {
        const payload = await service.memberships.benefits.list({
          page: 1,
          pageSize: 20,
          planId: String(rank),
        });
        const benefits = unwrapSdkworkMembershipPageItems<unknown>(payload)
          .map(mapAngelBenefit)
          .filter((benefit): benefit is SdkworkAngelBenefit => benefit !== null);
        return [rank, benefits] as const;
      } catch {
        return [rank, [] as SdkworkAngelBenefit[]] as const;
      }
    }),
  );
  return Object.fromEntries(entries);
}

/**
 * Load the angel (investment) catalog: the program projection, the
 * `investment`/`angel` package groups, and the display rights of every tier.
 */
export async function loadSdkworkAngelCatalog(): Promise<SdkworkAngelCatalog | null> {
  try {
    const service = getSdkworkMembershipService();
    const [programPayload, groupsPayload] = await Promise.all([
      service.memberships.programs.retrieve("angel"),
      service.memberships.packageGroups.list({
        page: 1,
        pageSize: ANGEL_PAGE_SIZE,
        category: "investment",
        audience: "angel",
      }),
    ]);
    const program = mapAngelProgram(unwrapSdkworkMembershipResponse<unknown>(programPayload));
    if (!program) {
      return null;
    }
    const groups = unwrapSdkworkMembershipPageItems<unknown>(groupsPayload)
      .map(mapAngelPackageGroup)
      .filter((group): group is SdkworkAngelPackageGroup => group !== null)
      .sort(
        (left, right) => left.sortWeight - right.sortWeight || left.id - right.id,
      );
    const ranks = [...new Set(groups.flatMap((group) => group.packages.map((pkg) => pkg.planRank)))]
      .filter((rank) => rank > 0);
    const benefitsByRank = await loadAngelBenefitsByRank(service, ranks);
    return { program, groups, benefitsByRank };
  } catch {
    return null;
  }
}

/**
 * Membership tier key used for an angel package.
 *
 * Angel purchases grant an investor qualification, never a compute membership
 * tier, so the key is deliberately outside the personal/team tier vocabulary
 * and only exists to label the checkout.
 */
export function resolveAngelMembershipTierKey(planRank: number): string {
  return `angel-${planRank > 0 ? planRank : "tier"}`;
}

export function formatAngelPackagePrice(price: string, locale: string): string {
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
