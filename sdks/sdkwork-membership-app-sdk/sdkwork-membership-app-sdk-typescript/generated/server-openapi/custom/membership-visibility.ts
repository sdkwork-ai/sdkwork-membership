/** Additional read-only policy projection for catalog package consumers. */
declare module '../src/types/app-membership-package-item' {
  interface AppMembershipPackageItem { isVisibleOnStorefront?: boolean }
}
declare module '../src/types/common' {
  interface QueryParams { visible_on_storefront?: boolean }
}
