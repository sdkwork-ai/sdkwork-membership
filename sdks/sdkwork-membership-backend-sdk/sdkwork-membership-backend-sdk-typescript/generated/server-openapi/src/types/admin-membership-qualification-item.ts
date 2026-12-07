/** One qualification a plan grants. Qualifications are status/capability grants rather than consumable balances; fulfillment snapshots them into per-subject qualification grants. */
export interface AdminMembershipQualificationItem {
  /** Stable qualification code referenced by grants and audit rows. */
  code: string;
  name: string;
  /** `investor` carries angel-investor rights; `enterprise` carries organization capabilities; `membership` carries a generic membership status; `service` carries a service entitlement. */
  qualificationType: 'investor' | 'enterprise' | 'membership' | 'service';
  description?: string | null;
  status: 'active' | 'inactive';
}
