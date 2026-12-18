export interface AdminTeamSeatBulkReleaseCommand {
  organizationId?: string | null;
  userIds: string[];
  idempotencyKey?: string | null;
}
