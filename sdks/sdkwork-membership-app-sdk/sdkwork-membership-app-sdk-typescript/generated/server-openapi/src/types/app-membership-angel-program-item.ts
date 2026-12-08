/** Public angel membership program projection. Angel membership is a tenant-scoped program: `enabled` gates whether angel packages are sellable at all, and `maxMembers` caps how many distinct users may hold a non-expired angel subscription (0 means unlimited). Remaining places are `maxMembers - memberCount` when a cap exists. */
export interface AppMembershipAngelProgramItem {
  /** Whether angel packages may be purchased right now. */
  enabled: boolean;
  /** Maximum distinct active angel members; 0 means unlimited. */
  maxMembers: string;
  /** Distinct users whose non-expired angel subscription reserves a place. */
  memberCount: string;
  /** True only when the program is enabled and a place is still free. */
  purchasable: boolean;
}
