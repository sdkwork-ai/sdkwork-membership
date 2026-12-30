import type { SdkworkSubscriptionCatalogPlanCardModel } from "../subscription-catalog-content";
import { SdkworkSubscriptionCatalogPlanCard } from "./subscription-catalog-plan-card";

interface SubscriptionCatalogPlanGridProps {
  onSelectPlan: (plan: SdkworkSubscriptionCatalogPlanCardModel) => void;
  plans: SdkworkSubscriptionCatalogPlanCardModel[];
}

export function SubscriptionCatalogPlanGrid({
  onSelectPlan,
  plans,
}: SubscriptionCatalogPlanGridProps) {
  return (
    <div className="mx-auto w-full max-w-7xl px-6">
      <div className="grid grid-cols-1 gap-6 md:grid-cols-2 lg:grid-cols-4">
        {plans.map((plan) => (
          <SdkworkSubscriptionCatalogPlanCard
            actionDisabled={plan.disabled}
            actionLabel={plan.buttonText}
            description={plan.subtitle}
            features={plan.features.map((feature) => ({
              ...(feature.emptyCheck ? { emptyCheck: true } : {}),
              ...(feature.tag ? { tag: feature.tag } : {}),
              text: feature.text,
            }))}
            highlightLabel={plan.pointsAllowanceLabel}
            highlightSecondary={plan.pointsConversionLabel}
            key={plan.id}
            name={plan.name}
            onAction={() => onSelectPlan(plan)}
            originalPriceLabel={plan.originalPriceLabel || undefined}
            periodLabel={plan.packagePeriodLabel}
            priceLabel={plan.priceLabel}
            pricePrefix="¥"
            tone="orange"
          />
        ))}
      </div>
    </div>
  );
}
