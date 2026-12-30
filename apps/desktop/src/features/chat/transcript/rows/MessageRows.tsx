import { useState } from "react";
import { InlineChip, Notice, renderSkillTokens } from "@aidex/ui/components";
import { Markdown, Message } from "@aidex/ui/chat";
import { SparklesIcon } from "@aidex/ui/icons";
import { Button } from "@aidex/ui/primitives";
import type { SavedText } from "@aidex/client/chat";
import { ATTACHMENT_ONLY_CONTENT } from "@aidex/client/dto/attachments";
import { SentAttachments } from "../../attachments/SentAttachments";
import { skillNameOf } from "../../composer/composerText";
import type { TranscriptItem } from "../transcriptItems";
import { useTranscript } from "../TranscriptContext";
import { messageSource, useSavedText, type SavedTextView } from "../useSavedText";
import { MissingText } from "./SavedText";

type Row<T extends TranscriptItem["type"]> = { item: Extract<TranscriptItem, { type: T }> };

/** The text of a message. One that is cut off is read in full when someone asks for the rest. */
function useMessageText(text: string, saved: SavedText | undefined): SavedTextView & { readAll?: () => void } {
  const { scope } = useTranscript();
  const [isWanted, setIsWanted] = useState(false);
  const isCut = saved?.truncated === true;
  const view = useSavedText(isCut ? messageSource(scope, saved.index) : undefined, text, isWanted);
  return { ...view, readAll: isCut && !isWanted ? () => setIsWanted(true) : undefined };
}

function Rest({ view }: { view: ReturnType<typeof useMessageText> }) {
  if (!view.readAll) return <MissingText saved={view} />;
  return (
    <Button variant="ghost" size="sm" onClick={view.readAll}>
      Show the whole message
    </Button>
  );
}

/** What the user sent: the text with its skills, and the attachments. */
export function UserRow({ item: { text, saved, sent } }: Row<"user">) {
  const view = useMessageText(text, saved);
  const attachments = sent?.attachments ?? [];
  // A message sent with attachments only stores a fixed marker as its text.
  const shown = attachments.length > 0 && view.text === ATTACHMENT_ONLY_CONTENT ? "" : view.text;
  return (
    <>
      {attachments.length > 0 ? <SentAttachments attachments={attachments} /> : null}
      {shown ? (
        <Message role="user" meta={sent?.web_search ? "With web search" : undefined}>
          <UserText text={shown} skills={sent?.skills} />
        </Message>
      ) : null}
      <Rest view={view} />
    </>
  );
}

/** User text with each invoked `$skill` mention as a chip; other `$words` stay text. */
function UserText({ text, skills }: { text: string; skills?: string[] }) {
  const { skill } = useTranscript();
  if (!skills?.length) return <>{text}</>;
  return (
    <>
      {renderSkillTokens(text, (name, raw) => {
        const id = skills.find((candidate) => skillNameOf(candidate) === name);
        if (!id) return null;
        const info = skill?.(id);
        return (
          <InlineChip
            label={info?.display_name ?? name}
            icon={<SparklesIcon />}
            kindLabel="Skill"
            rawText={raw}
            tooltip={info ? `${raw} — ${info.description}` : `${raw} (${id})`}
          />
        );
      })}
    </>
  );
}

/** What the model wrote. */
export function TextRow({ item: { text, saved } }: Row<"text">) {
  const { openLink } = useTranscript();
  const view = useMessageText(text, saved);
  return (
    <Message role="assistant">
      <Markdown source={view.text ?? ""} onOpenLink={openLink} />
      <Rest view={view} />
    </Message>
  );
}

/** Something the run says about itself, such as a request it repeats or a model it changes. */
export function NoticeRow({ item: { notice } }: Row<"notice">) {
  if (notice.kind === "retry")
    return <Notice tone="warning">The model did not answer, so AiDEX asks again (attempt {notice.attempt}). {notice.reason}</Notice>;
  if (notice.kind === "fallback")
    return (
      <Notice tone="warning">
        {notice.from} did not answer, so {notice.to} goes on. {notice.reason}
      </Notice>
    );
  const tone = notice.level === "error" ? "danger" : notice.level === "warning" ? "warning" : "info";
  return (
    <Notice tone={tone}>
      {notice.source ? `${notice.source}: ` : ""}
      {notice.message}
    </Notice>
  );
}
