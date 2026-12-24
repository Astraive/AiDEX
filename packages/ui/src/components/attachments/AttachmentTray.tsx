"use client";

import { cn } from "cn";
import { useEffect, useId, useState, type ReactNode } from "react";
import {
  Attachment,
  AttachmentActions,
  AttachmentContent,
  AttachmentDescription,
  AttachmentMedia,
  AttachmentTitle,
} from "#components/ui/attachment";
import { FileCodeIcon, FileIcon } from "../../icons/development";
import { ImageIcon, RefreshIcon, XIcon } from "../../icons/interface";
import { FileTextIcon } from "../../icons/objects";
import { IconButton } from "../../primitives/IconButton";
import { Tooltip } from "../../primitives/Tooltip";
import { formatAttachmentSize } from "../../utils/format";
import { ImageLightbox, type LightboxImage } from "./ImageLightbox";
import {
  attachmentKindLabel,
  normalizeAttachmentKind,
  progressPercent,
  safeImageDataUrl,
  type AttachmentKind,
} from "./model";

/** `pending` waits to upload (e.g. until the conversation exists); `ready` is uploaded. */
export type AttachmentUploadStatus = "pending" | "uploading" | "ready" | "failed";

export type AttachmentTrayItem = {
  id: string;
  name: string;
  /** Images show their picture, other kinds an icon. Unknown kinds read as "File". */
  kind: AttachmentKind | (string & {});
  /** Size in bytes, shown as "3.2 MB" or "48 KB". */
  size?: number;
  /** Thumbnail for an image: a `data:image/...` URL. Other URLs are ignored (the release CSP allows `data:` images only). */
  previewUrl?: string;
  status?: AttachmentUploadStatus;
  /** Upload progress from 0 to 1 while `uploading`. */
  progress?: number;
  /** Why the upload failed (default "Upload failed"). */
  error?: string;
  /** Replaces the status text, e.g. "Converting…" or "Remove to send". */
  statusText?: string;
};

export type AttachmentTrayProps = {
  items: readonly AttachmentTrayItem[];
  /** Adds an X button to every attachment (`Remove <name>`). */
  onRemove?: (id: string) => void;
  /** Adds a retry button to failed uploads (`Retry upload for <name>`). */
  onRetry?: (id: string) => void;
  /** Replaces the built-in image preview (an `ImageLightbox` over the tray's images). */
  onPreview?: (id: string) => void;
  /** Makes the names of files buttons, e.g. to open a text preview. */
  onOpen?: (id: string) => void;
  /** Disables remove and retry, e.g. while the message is being sent. */
  disabled?: boolean;
  /** Accessible name of the group (default "Attachments"). */
  label?: string;
  className?: string;
};

const KIND_ICON: Record<AttachmentKind, ReactNode> = {
  image: <ImageIcon />,
  pdf: <FileTextIcon />,
  text: <FileCodeIcon />,
  file: <FileIcon />,
};

function failureText(item: AttachmentTrayItem): string {
  return item.error?.trim() || "Upload failed";
}

/**
 * What the message will carry, above the text of the composer: one card each with a picture or an icon, the
 * name, and its size or how the upload goes. A failed upload says why and is announced.
 */
export function AttachmentTray({
  items,
  onRemove,
  onRetry,
  onPreview,
  onOpen,
  disabled = false,
  label = "Attachments",
  className,
}: AttachmentTrayProps) {
  const baseId = useId();
  const [lightboxIndex, setLightboxIndex] = useState<number | null>(null);
  const images = items.filter((item) => normalizeAttachmentKind(item.kind) === "image");
  const failed = items.filter((item) => item.status === "failed");
  const lightboxImages: LightboxImage[] = images.map((item) => ({
    name: item.name,
    src: safeImageDataUrl(item.previewUrl),
  }));
  // Forget an open preview once its images are gone, so new ones never open it by themselves.
  const hasImages = images.length > 0;
  useEffect(() => {
    if (!hasImages) setLightboxIndex(null);
  }, [hasImages]);

  const openPreview = (id: string) => {
    if (onPreview) {
      onPreview(id);
      return;
    }
    const index = images.findIndex((item) => item.id === id);
    if (index >= 0) setLightboxIndex(index);
  };

  if (items.length === 0) return null;

  return (
    <div className={cn("w-full min-w-0 cursor-default", className)} role="group" aria-label={label}>
      <ul className="flex min-w-0 flex-wrap gap-2">
        {items.map((item, index) => {
          const kind = normalizeAttachmentKind(item.kind);
          const src = kind === "image" ? safeImageDataUrl(item.previewUrl) : undefined;
          const isFailed = item.status === "failed";
          const uploading = item.status === "uploading";
          const percent = progressPercent(item.progress);
          const size = item.size !== undefined ? formatAttachmentSize(item.size) : "";
          const facts = [attachmentKindLabel(kind), size].filter(Boolean).join(" · ");
          const status = item.statusText ?? (uploading ? `Uploading, ${percent}%` : isFailed ? failureText(item) : facts);
          const statusId = `${baseId}-status-${index}`;
          return (
            <li key={item.id} className="max-w-full min-w-0">
              <Attachment
                size="sm"
                state={isFailed ? "error" : uploading ? "uploading" : "done"}
                className="w-60 flex-nowrap overflow-hidden bg-card focus-within:ring-0"
              >
                {src ? (
                  <Tooltip content={item.name} describe={false}>
                    <button
                      type="button"
                      className="shrink-0 cursor-zoom-in rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-ring"
                      aria-label={`Preview ${item.name}`}
                      onClick={() => openPreview(item.id)}
                    >
                      <AttachmentMedia variant="image">
                        <img src={src} alt="" draggable={false} />
                      </AttachmentMedia>
                    </button>
                  </Tooltip>
                ) : (
                  <AttachmentMedia aria-hidden="true">{KIND_ICON[kind]}</AttachmentMedia>
                )}
                <AttachmentContent>
                  <Tooltip content={item.name} describe={false}>
                    {onOpen && kind !== "image" ? (
                      <button
                        type="button"
                        className="block max-w-full cursor-pointer truncate rounded-sm font-medium outline-none hover:underline focus-visible:ring-2 focus-visible:ring-ring"
                        onClick={() => onOpen(item.id)}
                      >
                        {item.name}
                      </button>
                    ) : (
                      <AttachmentTitle className="animate-none">{item.name}</AttachmentTitle>
                    )}
                  </Tooltip>
                  <Tooltip content={status} describe={false} disabled={!isFailed}>
                    <AttachmentDescription
                      id={statusId}
                      className="tabular-nums"
                      {...(uploading
                        ? {
                            role: "progressbar",
                            "aria-label": `Uploading ${item.name}`,
                            "aria-valuemin": 0,
                            "aria-valuemax": 100,
                            "aria-valuenow": percent,
                          }
                        : null)}
                    >
                      {status}
                    </AttachmentDescription>
                  </Tooltip>
                </AttachmentContent>
                <AttachmentActions>
                  {isFailed && onRetry ? (
                    <IconButton
                      size="sm"
                      label={`Retry upload for ${item.name}`}
                      title={failureText(item)}
                      aria-describedby={statusId}
                      icon={<RefreshIcon />}
                      disabled={disabled}
                      onClick={() => onRetry(item.id)}
                    />
                  ) : null}
                  {onRemove ? (
                    <IconButton
                      size="sm"
                      label={`Remove ${item.name}`}
                      icon={<XIcon />}
                      disabled={disabled}
                      onClick={() => onRemove(item.id)}
                    />
                  ) : null}
                </AttachmentActions>
                {uploading ? (
                  <span
                    aria-hidden="true"
                    className="absolute bottom-0 left-0 h-0.5 bg-primary transition-[width] motion-reduce:transition-none"
                    style={{ width: `${percent}%` }}
                  />
                ) : null}
              </Attachment>
            </li>
          );
        })}
      </ul>
      <span className="sr-only" role="status">
        {failed.length > 0 ? `Upload failed for ${failed.map((item) => item.name).join(", ")}.` : ""}
      </span>
      <ImageLightbox
        open={lightboxIndex !== null && lightboxImages.length > 0}
        images={lightboxImages}
        index={Math.min(lightboxIndex ?? 0, Math.max(0, lightboxImages.length - 1))}
        onIndexChange={setLightboxIndex}
        onClose={() => setLightboxIndex(null)}
      />
    </div>
  );
}
