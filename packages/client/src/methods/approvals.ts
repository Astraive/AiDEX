import type {
  ApprovalContentParams,
  ApprovalList,
  ApprovalListParams,
  ContentChunk,
  Run,
} from "../dto/sessions";

/** Approval requests a run waits on. */
export type ApprovalsMethods = {
  "approval.list": { params: ApprovalListParams | undefined; result: ApprovalList };
  /** The complete arguments as JSON text, in pages. `approval.list` sends the start of a long value. */
  "approval.arguments": { params: ApprovalContentParams; result: ContentChunk };
  /** The complete preview as JSON text, in pages; `exists` is false when the approval has none. */
  "approval.preview": { params: ApprovalContentParams; result: ContentChunk };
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
