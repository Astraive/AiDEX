import { Notice } from "@aidex/ui/components";
import { TraceOutput } from "@aidex/ui/chat";
import { Button, Text } from "@aidex/ui/primitives";
import type { SavedTextView } from "../useSavedText";

/** What is missing of a text that is shown, and how to get it. Nothing when all of it is there. */
export function MissingText({ saved: { loading, error, readMore } }: { saved: SavedTextView }) {
  if (loading) return <Text tone="muted">Loading the rest…</Text>;
  return (
    <>
      {error ? <Notice tone="danger">The rest could not be read: {error}</Notice> : null}
      {readMore ? (
        <Button variant="ghost" size="sm" onClick={readMore}>
          {error ? "Try again" : "Show more"}
        </Button>
      ) : null}
    </>
  );
}

/** Text a tool received or wrote, with what is missing of it below. */
export function SavedOutput({ label, saved, tone }: { label: string; saved: SavedTextView; tone?: "danger" }) {
  return (
    <>
      {saved.text ? <TraceOutput label={label} text={saved.text} tone={tone} /> : null}
      <MissingText saved={saved} />
    </>
  );
}
