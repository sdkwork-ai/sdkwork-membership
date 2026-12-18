/** Result of deleting one department policy. Release closes grants whose final supporting source was the deleted policy; keep converts only those final-support grants to DIRECT (other sources untouched). */
export interface TeamSeatPolicyDeleteResult {
  policyId: string;
  releasedCount: number;
  retainedCount: number;
  convertedToDirectCount: number;
  seatsUsed: number;
  seatsPurchased: number;
}
