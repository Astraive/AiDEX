import type {
  Attachment,
  AttachmentContent,
  AttachmentExcludeParams,
  AttachmentFromWorkspaceParams,
  AttachmentList,
  AttachmentListParams,
  AttachmentReadParams,
  AttachmentUploadBeginParams,
  AttachmentUploadChunkParams,
  AttachmentUploadTicket,
} from "../dto/attachments";

/** Files staged for, or sent with, a message. */
export type AttachmentsMethods = {
  "attachment.upload.begin": {
    params: AttachmentUploadBeginParams;
    result: AttachmentUploadTicket;
  };
  "attachment.upload.chunk": {
    params: AttachmentUploadChunkParams;
    result: { received: number };
  };
  "attachment.upload.commit": { params: { upload_id: string }; result: Attachment };
  /** Works while the vault is locked. */
  "attachment.upload.abort": {
    params: { upload_id: string };
    result: { aborted: boolean };
  };
  "attachment.from_workspace": {
    params: AttachmentFromWorkspaceParams;
    result: Attachment;
  };
  "attachment.list": { params: AttachmentListParams; result: AttachmentList };
  "attachment.get": { params: { id: string }; result: Attachment };
  "attachment.read": { params: AttachmentReadParams; result: AttachmentContent };
  /** Staged attachments only (`attachment_sent` otherwise). */
  "attachment.delete": { params: { id: string }; result: { deleted: boolean } };
  "attachment.exclude": { params: AttachmentExcludeParams; result: Attachment };
};
