import type { PageInfo } from './page-info';
import type { TeamSeatAuditEntry } from './team-seat-audit-entry';

export interface SdkWorkPageDataTeamSeatAuditEntries {
  items: TeamSeatAuditEntry[];
  pageInfo: PageInfo;
}
