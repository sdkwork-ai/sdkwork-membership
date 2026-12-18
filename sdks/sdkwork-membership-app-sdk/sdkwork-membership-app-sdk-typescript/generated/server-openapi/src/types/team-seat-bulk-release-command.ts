export interface TeamSeatBulkReleaseCommand {
  userIds: string[];
  idempotencyKey?: string | null;
}
