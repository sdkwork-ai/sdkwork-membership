import {
  getSdkworkMembershipService,
  toSdkworkMembershipNumber,
  unwrapSdkworkMembershipPageItems,
  unwrapSdkworkMembershipResponse,
} from "@sdkwork/membership-service";
import { formatMoney } from "@sdkwork/utils/money";

/**
 * Public angel-membership program switch and headcount cap.
 *
 * `maxMembers === 0` means no cap; the remaining places are
 * `maxMembers - memberCount` when a cap exists.
 */
export interface SdkworkAngelProgram {
  enabled: boolean;
  maxMembers: number;
  memberCount: number;
  purchasable: boolean;
}

/** One sellable angel package inside a billing-cycle group. */
export interface SdkworkAngelPackage {
  id: string;
  numericId: number;
  name: string;
  description?: string;
  price: string;
  originalPrice?: string;
  pointAmount: number;
  durationDays: number;
  recurrenceCycle?: string;
  recommended: boolean;
  tags: string[];
  planRank: number;
}

/** Billing-cycle group (`year` / `once`) of angel packages. */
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

function mapAngelProgram(value: unknown): SdkworkAngelProgram | null {
  if (!value || typeof value !== "object") {
    return null;
  }
  const record = value as Record<string, unknown>;
  return {
    enabled: record.enabled === true,
    maxMembers: toSdkworkMembershipNumber(record.maxMembers),
    memberCount: toSdkworkMembershipNumber(record.memberCount),
    purchasable: record.purchasable === true,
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
  return {
    id,
    numericId: toSdkworkMembershipNumber(record.id),
    name: readText(record.planName) ?? readText(record.name) ?? id,
    ...(readText(record.description) ? { description: readText(record.description) } : {}),
    price: readText(record.price) ?? "0",
    ...(readText(record.originalPrice) ? { originalPrice: readText(record.originalPrice) } : {}),
    pointAmount: toSdkworkMembershipNumber(record.pointAmount),
    durationDays: toSdkworkMembershipNumber(record.durationDays, 365),
    ...(readText(record.recurrenceCycle ?? undefined)
      ? { recurrenceCycle: readText(record.recurrenceCycle ?? undefined) }
      : {}),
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
  return {
    id: toSdkworkMembershipNumber(record.id),
    name: readText(record.name) ?? "",
    ...(readText(record.description) ? { description: readText(record.description) } : {}),
    ...(readText(record.billingCycle ?? undefined)
      ? { billingCycle: readText(record.billingCycle ?? undefined) }
      : {}),
    durationDays: toSdkworkMembershipNumber(record.durationDays, 365),
    sortWeight: toSdkworkMembershipNumber(record.sortWeight),
    packages: [...packages].sort(
      (left, right) => left.planRank - right.planRank || left.numericId - right.numericId,
    ),
  };
}

/**
 * Read the angel program switch for the purchase surface.
 *
 * Returns `null` when the host backend does not expose the program yet, which
 * keeps the angel tab hidden instead of failing the whole catalog page.
 */
export async function loadSdkworkAngelProgram(): Promise<SdkworkAngelProgram | null> {
  try {
    const service = getSdkworkMembershipService();
    const payload = await service.memberships.angelProgram.retrieve();
    return mapAngelProgram(unwrapSdkworkMembershipResponse<unknown>(payload));
  } catch {
    return null;
  }
}

/**
 * Load the angel (investment) catalog: the program projection plus the
 * `investment`/`angel` package groups and their packages.
 */
export async function loadSdkworkAngelCatalog(): Promise<SdkworkAngelCatalog | null> {
  try {
    const service = getSdkworkMembershipService();
    const [programPayload, groupsPayload] = await Promise.all([
      service.memberships.angelProgram.retrieve(),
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
    return { program, groups };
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
