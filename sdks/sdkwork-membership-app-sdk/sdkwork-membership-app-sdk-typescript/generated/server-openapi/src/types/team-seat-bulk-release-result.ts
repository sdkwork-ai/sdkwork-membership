import type { TeamSeatBulkReleaseItem } from './team-seat-bulk-release-item';

export interface TeamSeatBulkReleaseResult {
  batchId: string;
  items: TeamSeatBulkReleaseItem[];
  successCount: number;
  skippedCount: number;
  failedCount: number;
  seatsUsed: number;
  seatsPurchased: number;
}
