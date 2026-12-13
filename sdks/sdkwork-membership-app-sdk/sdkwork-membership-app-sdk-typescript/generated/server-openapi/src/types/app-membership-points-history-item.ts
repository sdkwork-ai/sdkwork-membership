/** Membership points history item. */
export interface AppMembershipPointsHistoryItem {
  id: string;
  changeType: string;
  changePoints: string;
  balanceBeforePoints?: string;
  balanceAfterPoints: string;
  sourceType: string;
  remark?: string;
  createdAt?: string;
}
