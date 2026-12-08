import type { SdkworkSubscriptionCatalogTranslate } from "./subscription-catalog-host";

/** Optional copy overrides for the angel audience tab. */
export interface SdkworkSubscriptionCatalogAngelLabels {
  /** Angel tab label; defaults to `天使会员`. */
  angel?: string;
}

/**
 * Angel-membership capability handed to the shared catalog page.
 *
 * Supplying it lets the page read the tenant's angel program, render the angel
 * audience tab when the program is enabled, and mount the angel purchase
 * surface. Hosts that omit it keep the previous personal/team tabs untouched.
 */
export interface SdkworkSubscriptionCatalogAngelProps {
  labels?: SdkworkSubscriptionCatalogAngelLabels;
  /** Localized lookup used for the angel surface copy. */
  translate?: SdkworkSubscriptionCatalogTranslate;
}
