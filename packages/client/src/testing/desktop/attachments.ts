import type { AttachmentsMethods } from "../../methods/attachments";
import type { Handlers } from "../handlers";
import { whileUnlocked, type DesktopState } from "./state";

/** No conversation of the mock drive has attachments; uploads are not answered. */
export function attachmentsHandlers(state: DesktopState): Handlers<AttachmentsMethods> {
  return whileUnlocked<Handlers<AttachmentsMethods>>(state, {
    "attachment.list": () => ({
      attachments: [],
      total_attachments: 0,
      offset: 0,
      next_offset: null,
      truncated: false,
    }),
  });
}
