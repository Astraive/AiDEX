import type { ExecutionStatus } from "../dto/execution";
import type { ConversationListParams } from "./conversationMeta";
import type {
  ContentChunk,
  ConversationForkParams,
  ConversationList,
  HistoryPage,
  HistoryScope,
  Run,
  SendParams,
  SessionConfig,
  SessionDetail,
  SessionSummary,
} from "../dto/sessions";

/** Conversations, their messages and history, and the runs that answer them. */
export type ConversationMethods = {
  "conversation.list": { params: ConversationListParams | undefined; result: ConversationList };
  /** With `space_id` it starts in that space, or not at all when there is none with that id. */
  "conversation.create": {
    params: SessionConfig & { space_id?: string };
    result: SessionDetail;
  };
  "conversation.fork": { params: ConversationForkParams; result: SessionDetail };
  "conversation.get": {
    params: { id: string; message_offset?: number; message_limit?: number };
    result: SessionDetail;
  };
  "history.list": {
    params: HistoryScope & { offset?: number; limit?: number };
    result: HistoryPage;
  };
  "history.read": {
    params: HistoryScope & {
      index: number;
      field?: "content" | "tool_arguments" | "provider_metadata";
      call_index?: number;
      offset?: number;
      limit?: number;
    };
    result: ContentChunk;
  };
  "conversation.delete": {
    params: { id: string };
    result: { deleted: boolean };
  };
  "conversation.pin": {
    params: { id: string; pinned: boolean };
    result: SessionSummary;
  };
  "message.send": { params: SendParams; result: Run };
  "agent.start": { params: SendParams; result: Run };
  "run.get": { params: { id: string }; result: Run };
  "run.cancel": { params: { id: string }; result: Run };
  /**
   * The result of one tool call, by its id in the stored messages, in 64 KiB pages. An id with
   * several results needs the `original_index` of one as `message_index`. `complete` is false when
   * only what a model read of the result is left.
   */
  "run.tool_output": {
    params: {
      run_id: string;
      call_id: string;
      message_index?: number;
      offset?: number;
      limit?: number;
    };
    result: ContentChunk & { complete: boolean };
  };
  "run.resume": { params: { id: string }; result: Run };
  "agent.configuration.set": {
    params: { session_id: string; configuration: SessionConfig };
    result: SessionConfig;
  };
  /** Engine capabilities on this computer, with bounded session and run summaries. */
  "execution.status": { params: undefined; result: ExecutionStatus };
};
