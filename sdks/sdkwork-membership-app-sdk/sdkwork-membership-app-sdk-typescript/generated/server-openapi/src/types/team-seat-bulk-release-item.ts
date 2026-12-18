export interface TeamSeatBulkReleaseItem {
  userId: string;
  status: 'success' | 'skipped' | 'failed';
  reason: string | null;
}
