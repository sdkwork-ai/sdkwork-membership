/** Result of removing one member from the pool blacklist. Auto policies are re-evaluated immediately; login claims wait for the next explicit login trigger and a released DIRECT claim is never restored automatically. */
export interface TeamSeatBlacklistResult {
  userId: string;
  removed: boolean;
  revokedGrantCount: number;
  allocatedCount: number;
  seatsUsed: number;
  seatsPurchased: number;
}
