import type { SdkWorkResourceDataMembershipProgram } from './sdk-work-resource-data-membership-program';

export interface ProgramsRetrieveResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataMembershipProgram;
  /** Server-owned request correlation id. */
  traceId: string;
}
