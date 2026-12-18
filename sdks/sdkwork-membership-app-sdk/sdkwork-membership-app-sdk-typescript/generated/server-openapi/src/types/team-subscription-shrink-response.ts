import type { SdkWorkResourceDataTeamSubscriptionShrinkOutcome } from './sdk-work-resource-data-team-subscription-shrink-outcome';

export interface TeamSubscriptionShrinkResponse {
  code: 0;
  data: unknown & SdkWorkResourceDataTeamSubscriptionShrinkOutcome;
  /** Server-owned request correlation id. */
  traceId: string;
}
