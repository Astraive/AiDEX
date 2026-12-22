import type { ApprovalList, ApprovalListParams, Run } from "../dto/sessions";

/** Approval requests a run waits on. */
export type ApprovalsMethods = {
  "approval.list": { params: ApprovalListParams | undefined; result: ApprovalList };
  "approval.respond": {
    params: {
      id: string;
      fingerprint: string;
      approved: boolean;
      command_id: string;
    };
    result: Run;
  };
};
