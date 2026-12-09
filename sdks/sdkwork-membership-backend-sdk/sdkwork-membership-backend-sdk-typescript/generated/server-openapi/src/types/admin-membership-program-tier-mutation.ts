export interface AdminMembershipProgramTierMutation {
  planId: string;
  /** Maximum admitted members; 0 means no cap. */
  maxMembers?: string;
}
