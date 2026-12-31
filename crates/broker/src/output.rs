//! Live `process.output` events.
//!
//! Output is published only up to the last complete line, and never from the start of a
//! private-key block whose end line has not arrived, so a credential split across pipe
//! reads is redacted as one value. The complete output stays in the tool's result.

use aidex_core::EntityId;
use aidex_events::{EventKind, EventScope, EventSink, ProcessStream, redact_text};
use aidex_sandbox::CapturedOutput;

/// Largest `process.output` chunk, in bytes.
const MAX_CHUNK: usize = 8 * 1024;

/// Publish the parts of both streams of `output` after `offsets` that are safe to show
/// now (everything when `flush`, at exit).
pub(crate) fn stream(
    events: &dyn EventSink,
    scope: &EventScope,
    process_id: &EntityId,
    output: &CapturedOutput,
    offsets: &mut [usize; 2],
    flush: bool,
) {
    let [stdout, stderr] = offsets;
    for (stream, bytes, offset) in [
        (ProcessStream::Stdout, &output.stdout.bytes, stdout),
        (ProcessStream::Stderr, &output.stderr.bytes, stderr),
    ] {
        stream_output(events, scope, process_id, stream, bytes, offset, flush);
    }
}

/// Publish the part of `bytes` after `offset` that is safe to show now (everything when
/// `flush`) and advance `offset` past it.
fn stream_output(
    events: &dyn EventSink,
    scope: &EventScope,
    process_id: &EntityId,
    stream: ProcessStream,
    bytes: &[u8],
    offset: &mut usize,
    flush: bool,
) {
    let Some(pending) = bytes.get(*offset..).filter(|pending| !pending.is_empty()) else {
        return;
    };
    let end = if flush {
        pending.len()
    } else {
        publishable(pending)
    };
    let text = String::from_utf8_lossy(&pending[..end]);
    let redacted = redact_text(&text);
    let mut rest = redacted.as_ref();
    while !rest.is_empty() {
        let mut cut = rest.len().min(MAX_CHUNK);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let (chunk, after) = rest.split_at(cut);
        rest = after;
        let _ = events.emit(
            scope.clone(),
            EventKind::ProcessOutput {
                process_id: process_id.clone(),
                stream,
                chunk: chunk.to_owned(),
            },
        );
    }
    *offset += end;
}

/// How many leading bytes of `pending` may be published before the process
/// exits: whole lines only, ending before the first private-key block that
/// has no end line yet.
fn publishable(pending: &[u8]) -> usize {
    const BEGIN: &[u8] = b"-----BEGIN ";
    const DASHES: &[u8] = b"-----";
    let lines = pending
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |index| index + 1);
    let complete = &pending[..lines];
    let mut from = 0;
    while let Some(start) = find(complete, from, BEGIN) {
        let label_start = start + BEGIN.len();
        // `complete` ends with a newline, so every header line has an end.
        let line_end = find(complete, label_start, b"\n").unwrap_or(complete.len());
        let Some(label_end) = find(&complete[..line_end], label_start, DASHES) else {
            from = label_start;
            continue;
        };
        let label = &complete[label_start..label_end];
        let after = label_end + DASHES.len();
        if !label.windows(11).any(|window| window == b"PRIVATE KEY") {
            from = label_start;
            continue;
        }
        let footer = [b"-----END ".as_slice(), label, DASHES].concat();
        match find(complete, after, &footer) {
            Some(end) => from = end + footer.len(),
            None => return start,
        }
    }
    lines
}

/// Position of `needle` in `haystack` at or after `from`.
fn find(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    haystack
        .get(from..)?
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|at| from + at)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use aidex_events::MemoryEventSink;

    use super::*;

    fn published(events: &MemoryEventSink) -> String {
        events
            .events()
            .iter()
            .filter_map(|event| match &event.event {
                EventKind::ProcessOutput { chunk, .. } => Some(chunk.as_str()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn live_output_waits_for_complete_line_before_redacting_split_credentials() {
        let events = Arc::new(MemoryEventSink::new());
        let show = |id: &EntityId, stream, bytes: &[u8], offset: &mut usize, flush| {
            stream_output(
                events.as_ref(),
                &EventScope::global(),
                id,
                stream,
                bytes,
                offset,
                flush,
            );
        };
        let id = EntityId::new("process_fixture").unwrap();
        let mut offset = 0;
        show(
            &id,
            ProcessStream::Stdout,
            b"Authorization: Bearer fixture",
            &mut offset,
            false,
        );
        assert!(events.is_empty(), "an incomplete line is held");
        assert_eq!(offset, 0);
        let line = b"Authorization: Bearer fixture-secret-value\n";
        show(&id, ProcessStream::Stdout, line, &mut offset, false);
        assert!(!events.is_empty());
        assert!(!published(&events).contains("fixture-secret-value"));
        assert_eq!(offset, line.len());
        // Later output continues after what was published.
        let more = [line.as_slice(), b"build ok\npartial"].concat();
        show(&id, ProcessStream::Stdout, &more, &mut offset, false);
        assert!(published(&events).ends_with("build ok\n"));
        show(&id, ProcessStream::Stdout, &more, &mut offset, true);
        assert!(published(&events).ends_with("build ok\npartial"));
        assert_eq!(offset, more.len());
    }

    #[test]
    fn live_output_keeps_private_key_blocks_together_across_lines() {
        let events = Arc::new(MemoryEventSink::new());
        let show = |id: &EntityId, stream, bytes: &[u8], offset: &mut usize, flush| {
            stream_output(
                events.as_ref(),
                &EventScope::global(),
                id,
                stream,
                bytes,
                offset,
                flush,
            );
        };
        let id = EntityId::new("process_fixture").unwrap();
        let mut offset = 0;
        let header = b"before\n-----BEGIN PRIVATE KEY-----\n".as_slice();
        show(&id, ProcessStream::Stdout, header, &mut offset, false);
        assert_eq!(published(&events), "before\n", "the block start is held");
        let body = [header, b"cHJpdmF0ZS1rZXktcGF5bG9hZA==\n"].concat();
        show(&id, ProcessStream::Stdout, &body, &mut offset, false);
        assert!(!published(&events).contains("cHJpdmF0ZS1rZXktcGF5bG9hZA=="));
        let block = [body.as_slice(), b"-----END PRIVATE KEY-----\nafter\n"].concat();
        show(&id, ProcessStream::Stdout, &block, &mut offset, false);
        let text = published(&events);
        assert!(!text.contains("cHJpdmF0ZS1rZXktcGF5bG9hZA=="));
        assert!(text.contains(aidex_events::redact::REDACTED) && text.ends_with("after\n"));
        assert_eq!(offset, block.len());
        // Other PEM blocks (certificates) are not held.
        assert_eq!(
            publishable(b"-----BEGIN CERTIFICATE-----\nAAAA\n"),
            b"-----BEGIN CERTIFICATE-----\nAAAA\n".len()
        );
    }
}
