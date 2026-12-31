//! The latest output of a terminal as text, within fixed limits.

use std::str;

/// Lines a terminal keeps.
pub const MAX_LINES: usize = 5_000;
/// Bytes a terminal keeps, whatever its lines are like.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;

/// How far behind a cut a line may end for the text to begin after it.
const LINE_SEARCH: usize = 4 * 1024;
/// Dropped text is kept in the buffer until it is at least this long, so that not every
/// write moves the rest.
const COMPACT_AT: usize = 64 * 1024;

/// Turns what a terminal writes into text. A character can arrive in several reads: its
/// first bytes wait here for the rest. Bytes that are no UTF-8 become U+FFFD.
#[derive(Debug, Default)]
pub(crate) struct Decoder {
    pending: Vec<u8>,
}

impl Decoder {
    pub(crate) fn decode(&mut self, bytes: &[u8]) -> String {
        self.pending.extend_from_slice(bytes);
        let mut rest = self.pending.as_slice();
        let mut text = String::with_capacity(rest.len());
        loop {
            let error = match str::from_utf8(rest) {
                Ok(valid) => {
                    text.push_str(valid);
                    self.pending.clear();
                    return text;
                }
                Err(error) => error,
            };
            let (valid, after) = rest.split_at(error.valid_up_to());
            text.push_str(str::from_utf8(valid).unwrap_or_default());
            match error.error_len() {
                Some(invalid) => {
                    text.push(char::REPLACEMENT_CHARACTER);
                    rest = &after[invalid..];
                }
                None => {
                    self.pending = after.to_vec();
                    return text;
                }
            }
        }
    }

    /// The text of a character that was never completed.
    pub(crate) fn finish(&mut self) -> String {
        match self.pending.is_empty() {
            true => String::new(),
            false => {
                self.pending.clear();
                char::REPLACEMENT_CHARACTER.to_string()
            }
        }
    }
}

/// A place in the output is the number of bytes of text before it, from the first the
/// terminal wrote. It stays the same when older text is dropped.
#[derive(Debug)]
pub(crate) struct Scrollback {
    /// Dropped text up to `head`, then the text that is kept.
    text: String,
    head: usize,
    /// The place `head` is at.
    start: u64,
    /// Line ends in the text that is kept.
    lines: usize,
    max_lines: usize,
    max_bytes: usize,
}

impl Default for Scrollback {
    fn default() -> Self {
        Self::with_limits(MAX_LINES, MAX_BYTES)
    }
}

impl Scrollback {
    pub(crate) fn with_limits(max_lines: usize, max_bytes: usize) -> Self {
        Self {
            text: String::new(),
            head: 0,
            start: 0,
            lines: 0,
            max_lines,
            max_bytes,
        }
    }

    fn kept(&self) -> &str {
        &self.text[self.head..]
    }

    /// The place of the oldest text that is kept.
    #[cfg(test)]
    pub(crate) fn start(&self) -> u64 {
        self.start
    }

    /// The place after the latest text.
    pub(crate) fn end(&self) -> u64 {
        self.start + self.kept().len() as u64
    }

    /// Add `text`. `unread` is the first place an attached client has yet to read: lines
    /// from there on are dropped only for the limit of bytes.
    pub(crate) fn push(&mut self, text: &str, unread: Option<u64>) {
        self.text.push_str(text);
        self.lines += line_ends(text);
        self.trim(unread);
    }

    pub(crate) fn trim(&mut self, unread: Option<u64>) {
        let over = self.kept().len().saturating_sub(self.max_bytes);
        if over > 0 {
            let kept = self.kept();
            let cut = ceil_char_boundary(kept, over);
            let search = &kept.as_bytes()[cut..kept.len().min(cut + LINE_SEARCH)];
            let line_end = search.iter().position(|byte| *byte == b'\n');
            self.drop_first(line_end.map_or(cut, |end| cut + end + 1));
        }
        while self.lines > self.max_lines {
            let Some(line_end) = self.kept().find('\n') else {
                break;
            };
            let cut = line_end + 1;
            if unread.is_some_and(|place| self.start + cut as u64 > place) {
                break;
            }
            self.drop_first(cut);
        }
        if self.head >= COMPACT_AT.max(self.text.len() / 4) {
            self.text.drain(..self.head);
            self.head = 0;
        }
    }

    fn drop_first(&mut self, bytes: usize) {
        self.lines -= line_ends(&self.kept()[..bytes]);
        self.head += bytes;
        self.start += bytes as u64;
    }

    /// Whether output can be read from `place` on: it is not ahead of the latest text and
    /// not inside a character. A place whose text was dropped is fine.
    pub(crate) fn is_place(&self, place: u64) -> bool {
        match place.checked_sub(self.start) {
            None => true,
            Some(offset) => {
                usize::try_from(offset).is_ok_and(|offset| self.kept().is_char_boundary(offset))
            }
        }
    }

    /// At most about `limit` bytes of text from `place` on, or from the oldest that is kept,
    /// with the place they begin at.
    pub(crate) fn read(&self, place: u64, limit: usize) -> (u64, &str) {
        let from = place.max(self.start);
        let offset = usize::try_from(from - self.start).unwrap_or(usize::MAX);
        let rest = self.kept().get(offset..).unwrap_or_default();
        (from, &rest[..ceil_char_boundary(rest, limit)])
    }
}

fn line_ends(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

/// The first place at or after `index` that is not inside a character.
fn ceil_char_boundary(text: &str, index: usize) -> usize {
    (index..text.len())
        .find(|index| text.is_char_boundary(*index))
        .unwrap_or(text.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_split_across_reads_is_put_together() {
        let text = "a é € 😀 z";
        for size in 1..=text.len() {
            let mut decoder = Decoder::default();
            let decoded: String = text
                .as_bytes()
                .chunks(size)
                .map(|read| decoder.decode(read))
                .collect();
            assert_eq!(decoded, text, "reads of {size} bytes");
            assert_eq!(decoder.finish(), "");
        }
    }

    #[test]
    fn bytes_that_are_no_text_are_replaced_and_hold_nothing_up() {
        let mut decoder = Decoder::default();
        assert_eq!(decoder.decode(b"a\xffb"), "a\u{fffd}b");
        // The start of a character, and then something else.
        assert_eq!(decoder.decode(b"\xe2\x82"), "");
        assert_eq!(decoder.decode(b"x"), "\u{fffd}x");
        // The start of a character, and then nothing.
        assert_eq!(decoder.decode(b"\xf0\x9f"), "");
        assert_eq!(decoder.finish(), "\u{fffd}");
        assert_eq!(decoder.finish(), "");
    }

    #[test]
    fn only_the_latest_lines_are_kept_and_places_stay_the_same() {
        let mut scrollback = Scrollback::with_limits(3, 1000);
        for line in 1..=5 {
            scrollback.push(&format!("line {line}\n"), None);
        }
        scrollback.push("$ ", None);
        assert_eq!(scrollback.start(), 14);
        assert_eq!(scrollback.end(), 37);
        let all = (14, "line 3\nline 4\nline 5\n$ ");
        assert_eq!(
            scrollback.read(0, 1000),
            all,
            "from the oldest that is left"
        );
        assert_eq!(scrollback.read(14, 1000), all);
        assert_eq!(scrollback.read(28, 7), (28, "line 5\n"));
        assert_eq!(scrollback.read(37, 1000), (37, ""));
    }

    #[test]
    fn a_line_without_an_end_is_cut_between_characters() {
        let mut scrollback = Scrollback::with_limits(3, 10);
        scrollback.push(&"é".repeat(8), None);
        assert_eq!(scrollback.read(0, 1000), (6, "ééééé"));
        // Where a line ends close behind the cut, the text begins with the next one.
        scrollback.push("ab\ncd", None);
        assert_eq!(scrollback.read(0, 1000), (19, "cd"));
    }

    #[test]
    fn lines_an_attached_client_has_not_read_wait_within_the_limit_of_bytes() {
        let mut scrollback = Scrollback::with_limits(2, 20);
        for _ in 0..5 {
            scrollback.push("ab\n", Some(3));
        }
        assert_eq!(scrollback.start(), 3);
        scrollback.trim(Some(9));
        assert_eq!(scrollback.start(), 9);
        scrollback.push(&"cd\n".repeat(20), Some(9));
        assert!(scrollback.end() - scrollback.start() <= 20);
        scrollback.trim(None);
        assert_eq!(scrollback.read(0, 1000).1, "cd\ncd\n");
    }

    #[test]
    fn a_place_is_never_ahead_or_inside_a_character() {
        let mut scrollback = Scrollback::with_limits(1, 1000);
        scrollback.push("old\naé\n", None);
        assert_eq!(scrollback.start(), 4);
        for place in [0, 1, 4, 5, 7, 8] {
            assert!(scrollback.is_place(place), "{place}");
        }
        for place in [6, 9, u64::MAX] {
            assert!(!scrollback.is_place(place), "{place}");
        }
    }

    #[test]
    fn long_output_stays_within_the_limits_and_memory_is_given_back() {
        let mut scrollback = Scrollback::default();
        for number in 0..40 {
            let line = char::from(b'a' + number % 26).to_string().repeat(1024);
            scrollback.push(&format!("{line}\n").repeat(1024), None);
        }
        assert!(scrollback.lines <= MAX_LINES);
        assert_eq!(scrollback.lines, MAX_LINES);
        assert_eq!(scrollback.end(), 40 * 1024 * 1025);
        assert!(scrollback.text.len() < 2 * MAX_BYTES);
        let mut wide = Scrollback::default();
        wide.push(&"x".repeat(3 * MAX_BYTES), None);
        assert_eq!(wide.kept().len(), MAX_BYTES);
        assert_eq!(wide.text.len(), MAX_BYTES);
    }
}
