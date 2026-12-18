/** Result of removing one member from the seat blacklist; auto policies are re-evaluated immediately, login waits for a trigger and a released DIRECT claim is never restored. */
export interface AdminTeamSeatBlacklistResult {
  userId: string;
  removed: boolean;
  revokedGrantCount: string;
  allocatedCount: string;
  seatsUsed: string;
  seatsPurchased: string;
}
