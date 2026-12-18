/** Result of deleting one department policy with release or keep-convert semantics. */
export interface AdminTeamSeatPolicyDeleteResult {
  policyId: string;
  releasedCount: string;
  retainedCount: string;
  convertedToDirectCount: string;
  seatsUsed: string;
  seatsPurchased: string;
}
