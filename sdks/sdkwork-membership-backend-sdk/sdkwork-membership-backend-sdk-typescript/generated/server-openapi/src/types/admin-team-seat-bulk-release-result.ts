import type { TeamSeatBulkReleaseItem } from './team-seat-bulk-release-item';

export interface AdminTeamSeatBulkReleaseResult {
  batchId: string;
  items: TeamSeatBulkReleaseItem[];
  successCount: string;
  skippedCount: string;
  failedCount: string;
  seatsUsed: string;
  seatsPurchased: string;
}
