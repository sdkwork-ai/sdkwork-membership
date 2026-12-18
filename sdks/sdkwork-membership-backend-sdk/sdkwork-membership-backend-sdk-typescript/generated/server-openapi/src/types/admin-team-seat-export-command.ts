export interface AdminTeamSeatExportCommand {
  /** Target organization id. The server authorizes it against the resolved admin subject. */
  organizationId?: string | null;
  /** Optional name, username, email, phone or OneID search through the IAM scoped projection. */
  q?: string | null;
  state?: 'active' | 'suspended' | null;
  /** Only seats with an active claim of this source type. */
  source?: 'direct' | 'dept_auto' | 'dept_login' | 'external' | null;
}
