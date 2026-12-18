/** One active member blacklist entry inside an organization's team seat pool. */
export interface AdminTeamSeatBlacklistEntry {
  userId: string;
  reason?: string | null;
  state: 'active';
  addedByUserId: string;
  addedAt: string;
}
