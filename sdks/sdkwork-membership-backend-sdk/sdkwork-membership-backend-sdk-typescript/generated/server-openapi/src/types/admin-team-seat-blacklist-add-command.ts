/** Adds one active organization member to the pool blacklist and revokes every occupied grant/active claim of that member immediately. */
export interface AdminTeamSeatBlacklistAddCommand {
  organizationId: string;
  userId: string;
  reason?: string | null;
}
