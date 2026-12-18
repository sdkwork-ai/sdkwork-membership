export interface TeamSeatExportResult {
  fileName: string;
  csv: string;
  rowCount: number;
  /** True when the deterministic export row cap omitted matching in-scope rows. */
  truncated: boolean;
}
