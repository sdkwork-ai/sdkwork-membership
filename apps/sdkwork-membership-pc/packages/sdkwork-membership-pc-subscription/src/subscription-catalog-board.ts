import type { SdkworkSubscriptionCatalogTranslate } from "./subscription-catalog-host";

/** Optional copy overrides for the private board audience tab. */
export interface SdkworkSubscriptionCatalogBoardLabels {
  /** Board tab label; defaults to `私董会会员`. */
  board?: string;
}

/**
 * Private-board capability handed to the shared catalog page.
 *
 * Supplying it lets the page read the tenant's board program, render the board
 * audience tab when the program is enabled, and mount the board purchase
 * surface. Hosts that omit it keep the previous personal/team/angel tabs.
 */
export interface SdkworkSubscriptionCatalogBoardProps {
  labels?: SdkworkSubscriptionCatalogBoardLabels;
  translate?: SdkworkSubscriptionCatalogTranslate;
}
