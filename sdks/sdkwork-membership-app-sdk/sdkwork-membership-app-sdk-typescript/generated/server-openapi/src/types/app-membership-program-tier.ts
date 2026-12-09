/** One tier in the public qualification program projection. */
export interface AppMembershipProgramTier {
  /** Plan rank the tier's packages carry. */
  planRank: string;
  /** Maximum admitted members for this tier; 0 means no cap. */
  maxMembers: string;
  /** Distinct users whose non-expired subscription on this plan reserves a place. */
  memberCount: string;
  /** True only when the program is enabled and this tier still has a free place. */
  purchasable: boolean;
}
