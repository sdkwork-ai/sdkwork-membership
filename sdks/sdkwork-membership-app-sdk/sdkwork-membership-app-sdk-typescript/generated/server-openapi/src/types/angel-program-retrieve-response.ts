import type { SdkWorkResourceDataAngelProgram } from './sdk-work-resource-data-angel-program';

export interface AngelProgramRetrieveResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataAngelProgram;
  /** Server-owned request correlation id. */
  traceId: string;
}
