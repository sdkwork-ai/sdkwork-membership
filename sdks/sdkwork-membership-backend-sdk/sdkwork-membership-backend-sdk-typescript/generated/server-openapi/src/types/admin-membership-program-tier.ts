/** One qualification tier with its per-tier headcount cap and joined count. */
export interface AdminMembershipProgramTier {
  planId: string;
  planCode: string;
  name: string;
  rank: string;
  /** Maximum admitted members for this tier; 0 means no cap. */
  maxMembers: string;
  /** Distinct users whose non-expired subscription on this plan reserves a place. */
  memberCount: string;
}
