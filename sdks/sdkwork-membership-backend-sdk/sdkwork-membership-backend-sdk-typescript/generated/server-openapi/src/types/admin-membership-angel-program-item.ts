/** Operator-facing angel membership program read model. Angel membership is a tenant-scoped program: `enabled` gates whether angel packages are sellable at all, and `maxMembers` caps how many distinct users may hold a non-expired angel subscription (0 means unlimited). */
export interface AdminMembershipAngelProgramItem {
  enabled: boolean;
  /** Maximum distinct active angel members; 0 means unlimited. */
  maxMembers: string;
  /** Distinct users whose non-expired angel subscription reserves a place. */
  memberCount: string;
  updatedAt: string;
}
