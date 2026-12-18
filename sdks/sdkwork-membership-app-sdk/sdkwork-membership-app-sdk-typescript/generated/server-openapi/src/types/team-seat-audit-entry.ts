export interface TeamSeatAuditEntry {
  id: string;
  action: string;
  outcome: 'success' | 'skipped' | 'failure';
  reason: string | null;
  userId: string | null;
  actorUserId: string | null;
  actorType: string | null;
  actorRole: string | null;
  actorScope: string | null;
  batchId: string | null;
  detail: Record<string, unknown>;
  createdAt: string;
  subscriptionId: string;
}
