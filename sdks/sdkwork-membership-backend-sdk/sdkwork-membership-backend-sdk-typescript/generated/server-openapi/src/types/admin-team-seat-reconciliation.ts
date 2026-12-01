/** Result of reconciling the seat ledger with the IAM-owned roster. */
export interface AdminTeamSeatReconciliation {
  revokedCount: string;
  seatsUsed: string;
  seatsPurchased: string;
}
