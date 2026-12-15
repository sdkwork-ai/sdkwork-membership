/** Catalog presentation only: retain entitled plans, omit hidden purchase cards. */
export function storefrontPlans<T extends { rank?: number | string | null; id?: number | string | null }>(plans: readonly T[]): T[] {
  return plans.filter((plan) => Number(plan.rank ?? plan.id) !== 0);
}
export function visibleCatalogPackages<P extends { planRank?: number | string; id?: number | string; planId?: number | string }>(packages: readonly P[], plans: readonly { rank?: number | string; id?: number | string }[]): P[] {
  const allowed = new Set(plans.map(plan => String(plan.rank ?? plan.id)));
  return packages.filter(pkg => allowed.has(String(pkg.planRank ?? pkg.planId ?? pkg.id)));
}
