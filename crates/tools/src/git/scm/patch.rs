//! Unified diffs of one file: parsing git's, choosing hunks of one, and writing them for
//! files git has no diff for.

use std::fmt::Write as _;

use similar::TextDiff;

use crate::diff::looks_binary;

/// Largest patch of one file that is shown.
pub const MAX_PATCH_BYTES: usize = 8 * 1024 * 1024;
/// Longest time spent looking for the smallest diff of a file.
const DIFF_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// One hunk of a patch. Line counts are those of its header.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    /// What follows the closing `@@`, with its line end.
    heading: Vec<u8>,
    body: Vec<u8>,
}

/// A patch of one file.
#[derive(Clone, Debug, Default)]
pub(super) struct Patch {
    /// Everything before the first hunk.
    header: Vec<u8>,
    pub hunks: Vec<Hunk>,
    /// Every byte was understood, so the hunks can be applied one by one.
    pub complete: bool,
}

/// The lines of `bytes`, each with its line end.
fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.split_inclusive(|byte| *byte == b'\n')
}

/// `12` or `12,3`.
fn range(text: &str) -> Option<(u32, u32)> {
    match text.split_once(',') {
        Some((start, count)) => Some((start.parse().ok()?, count.parse().ok()?)),
        None => Some((text.parse().ok()?, 1)),
    }
}

fn hunk_header(line: &[u8]) -> Option<Hunk> {
    let rest = line.strip_prefix(b"@@ -")?;
    let end = rest.windows(3).position(|window| window == b" @@")?;
    let (old, new) = std::str::from_utf8(&rest[..end]).ok()?.split_once(" +")?;
    let ((old_start, old_lines), (new_start, new_lines)) = (range(old)?, range(new)?);
    Some(Hunk {
        old_start,
        old_lines,
        new_start,
        new_lines,
        heading: rest[end + 3..].to_vec(),
        body: Vec::new(),
    })
}

impl Patch {
    /// Parse git's patch of one file.
    pub fn parse(raw: &[u8]) -> Self {
        let mut patch = Self {
            complete: true,
            ..Self::default()
        };
        // Lines the current hunk still needs of the old and the new file.
        let mut left = (0, 0);
        for line in lines(raw) {
            if left == (0, 0) {
                if let Some(hunk) = hunk_header(line) {
                    left = (hunk.old_lines, hunk.new_lines);
                    patch.hunks.push(hunk);
                    continue;
                }
                // `\ No newline at end of file` belongs to the hunk it follows.
                if line.starts_with(b"\\")
                    && let Some(hunk) = patch.hunks.last_mut()
                {
                    hunk.body.extend_from_slice(line);
                    continue;
                }
                if patch.hunks.is_empty() {
                    patch.header.extend_from_slice(line);
                } else {
                    patch.complete = false;
                }
                continue;
            }
            let (old, new) = match line.first() {
                Some(b' ') => (1, 1),
                Some(b'-') => (1, 0),
                Some(b'+') => (0, 1),
                Some(b'\\') => (0, 0),
                _ => {
                    patch.complete = false;
                    return patch;
                }
            };
            left = (
                u32::saturating_sub(left.0, old),
                u32::saturating_sub(left.1, new),
            );
            if let Some(hunk) = patch.hunks.last_mut() {
                hunk.body.extend_from_slice(line);
            }
        }
        patch.complete &= left == (0, 0);
        patch
    }

    fn header_line(&self, prefix: &str) -> Option<&[u8]> {
        lines(&self.header).find_map(|line| line.strip_prefix(prefix.as_bytes()))
    }

    pub fn has(&self, prefix: &str) -> bool {
        self.header_line(prefix).is_some()
    }

    /// Whether this changes the lines of an ordinary file that stays where it is.
    pub fn edits_a_file(&self) -> bool {
        let special = [
            "new file mode",
            "deleted file mode",
            "rename from",
            "copy from",
            "Binary files",
            "GIT binary patch",
        ];
        let link_or_submodule = |line: &[u8]| {
            let line = line.trim_ascii_end();
            line.ends_with(b" 120000") || line.ends_with(b" 160000")
        };
        !special.iter().any(|prefix| self.has(prefix))
            && !["index ", "old mode", "new mode"]
                .iter()
                .any(|prefix| self.header_line(prefix).is_some_and(link_or_submodule))
    }

    /// A patch with only the hunks at `chosen` (ascending): one to apply, or with
    /// `reverse` one to take back. Git looks for a hunk where its header says it is once
    /// the hunks before it are done, so the line numbers count only the chosen ones.
    /// A change of the file mode is left out unless every hunk is chosen.
    pub fn select(&self, chosen: &[usize], reverse: bool) -> Vec<u8> {
        let mut out = Vec::new();
        let all = chosen.len() == self.hunks.len();
        for line in lines(&self.header) {
            if all || !(line.starts_with(b"old mode") || line.starts_with(b"new mode")) {
                out.extend_from_slice(line);
            }
        }
        let mut moved: i64 = 0;
        for hunk in chosen.iter().filter_map(|index| self.hunks.get(*index)) {
            let (mut old_start, mut new_start) = (hunk.old_start, hunk.new_start);
            let shifted = |start: u32| u32::try_from(i64::from(start) + moved).unwrap_or(0);
            if reverse {
                old_start = shifted(new_start);
            } else {
                new_start = shifted(old_start);
            }
            let grown = i64::from(hunk.new_lines) - i64::from(hunk.old_lines);
            moved += if reverse { -grown } else { grown };
            out.extend_from_slice(
                format!(
                    "@@ -{old_start},{} +{new_start},{} @@",
                    hunk.old_lines, hunk.new_lines
                )
                .as_bytes(),
            );
            out.extend_from_slice(&hunk.heading);
            out.extend_from_slice(&hunk.body);
        }
        out
    }

    /// Added and removed lines.
    pub fn counts(&self) -> (u32, u32) {
        let count = |marker: u8| {
            let found = self
                .hunks
                .iter()
                .flat_map(|hunk| lines(&hunk.body))
                .filter(|line| line.first() == Some(&marker))
                .count();
            u32::try_from(found).unwrap_or(u32::MAX)
        };
        (count(b'+'), count(b'-'))
    }
}

/// One side of a file's change.
#[derive(Clone, Copy, Debug)]
pub enum TextFile<'a> {
    Absent,
    Bytes(&'a [u8]),
}

impl<'a> TextFile<'a> {
    fn bytes(self) -> &'a [u8] {
        match self {
            Self::Absent => b"",
            Self::Bytes(bytes) => bytes,
        }
    }

    fn is_absent(self) -> bool {
        matches!(self, Self::Absent)
    }
}

/// `path` in a patch header, quoted as git does when it holds special characters.
fn header_path(prefix: &str, path: &str) -> String {
    let mut quoted = String::new();
    for ch in path.chars() {
        match ch {
            '"' | '\\' => quoted.extend(['\\', ch]),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            ch if ch.is_ascii_control() => {
                let _ = write!(quoted, "\\{:03o}", u32::from(ch));
            }
            ch => quoted.push(ch),
        }
    }
    if quoted == path {
        format!("{prefix}{path}")
    } else {
        format!("\"{prefix}{quoted}\"")
    }
}

/// The patch that turns `before` into `after`, as git writes one: empty when they are the
/// same, and without content when either is binary.
pub fn text_diff(path: &str, before: TextFile<'_>, after: TextFile<'_>) -> String {
    let (old, new) = (before.bytes(), after.bytes());
    if old == new && before.is_absent() == after.is_absent() {
        return String::new();
    }
    let (a, b) = (header_path("a/", path), header_path("b/", path));
    let mut text = format!("diff --git {a} {b}\n");
    if before.is_absent() {
        text.push_str("new file mode 100644\n");
    } else if after.is_absent() {
        text.push_str("deleted file mode 100644\n");
    }
    let from = if before.is_absent() { "/dev/null" } else { &a };
    let to = if after.is_absent() { "/dev/null" } else { &b };
    if looks_binary(old) || looks_binary(new) {
        let _ = writeln!(text, "Binary files {from} and {to} differ");
        return text;
    }
    if old.is_empty() && new.is_empty() {
        return text;
    }
    let _ = write!(text, "--- {from}\n+++ {to}\n");
    let (old, new) = (String::from_utf8_lossy(old), String::from_utf8_lossy(new));
    if before.is_absent() || after.is_absent() || old.is_empty() || new.is_empty() {
        // One hunk with every line, without looking for a smaller one.
        let count = |text: &str| text.split_inclusive('\n').count();
        let start = |count: usize| usize::from(count > 0);
        let (removed, added) = (count(&old), count(&new));
        let _ = writeln!(
            text,
            "@@ -{},{removed} +{},{added} @@",
            start(removed),
            start(added)
        );
        for (marker, side) in [('-', &old), ('+', &new)] {
            for line in side.split_inclusive('\n') {
                text.push(marker);
                text.push_str(line);
                if !line.ends_with('\n') {
                    text.push_str("\n\\ No newline at end of file\n");
                }
            }
        }
        return text;
    }
    let diff = TextDiff::configure()
        .timeout(DIFF_TIMEOUT)
        .diff_lines(old.as_ref(), new.as_ref());
    let _ = write!(text, "{}", diff.unified_diff().context_radius(3));
    text
}

/// Lines added and removed by [`text_diff`], and whether a side is binary.
pub fn text_change(patch: &str) -> (u32, u32, bool) {
    let patch = Patch::parse(patch.as_bytes());
    let (added, removed) = patch.counts();
    (added, removed, patch.has("Binary files"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PATCH: &str = "diff --git a/f b/f\nold mode 100644\nnew mode 100755\nindex 1..2\n\
--- a/f\n+++ b/f\n@@ -1,2 +1,4 @@ fn one()\n a\n+x\n+y\n b\n@@ -10,3 +12,2 @@\n c\n-d\n e\n\
@@ -20,2 +21,3 @@\n f\n+z\n g\n\\ No newline at end of file\n";

    #[test]
    fn a_patch_with_every_hunk_is_the_patch() {
        let patch = Patch::parse(PATCH.as_bytes());
        assert!(patch.complete && patch.edits_a_file());
        assert_eq!(patch.hunks.len(), 3);
        assert_eq!(patch.counts(), (3, 1));
        let all = patch.select(&[0, 1, 2], false);
        assert_eq!(String::from_utf8(all).unwrap(), PATCH);
    }

    #[test]
    fn chosen_hunks_count_only_the_chosen_ones_before_them() {
        let patch = Patch::parse(PATCH.as_bytes());
        let text = String::from_utf8(patch.select(&[1, 2], false)).unwrap();
        assert!(text.contains("@@ -10,3 +10,2 @@\n"), "{text}");
        assert!(text.contains("@@ -20,2 +19,3 @@\n"), "{text}");
        assert!(!text.contains("mode 100755") && !text.contains("fn one"));
        // Taking back works from the new file: only the chosen hunks above have moved.
        let text = String::from_utf8(patch.select(&[1, 2], true)).unwrap();
        assert!(text.contains("@@ -12,3 +12,2 @@\n"), "{text}");
        assert!(text.contains("@@ -22,2 +21,3 @@\n"), "{text}");
    }

    #[test]
    fn lines_that_look_like_headers_stay_in_their_hunk() {
        let raw = b"--- a/f\n+++ b/f\n@@ -1,2 +1,2 @@\n--- a/f\n-@@ -1 +1 @@\n+++ b/f\n+\n";
        let patch = Patch::parse(raw);
        assert!(patch.complete);
        assert_eq!((patch.hunks.len(), patch.counts()), (1, (2, 2)));
        let cut = Patch::parse(&raw[..raw.len() - 2]);
        assert!(!cut.complete);
    }

    #[test]
    fn written_patches_read_like_those_of_git() {
        let new = text_diff("a b.txt", TextFile::Absent, TextFile::Bytes(b"one\ntwo"));
        assert_eq!(
            new,
            "diff --git a/a b.txt b/a b.txt\nnew file mode 100644\n--- /dev/null\n\
+++ b/a b.txt\n@@ -0,0 +1,2 @@\n+one\n+two\n\\ No newline at end of file\n"
        );
        let gone = text_diff("x", TextFile::Bytes(b"one\n"), TextFile::Absent);
        assert!(gone.contains("deleted file mode") && gone.contains("@@ -1,1 +0,0 @@\n-one\n"));
        let edit = text_diff("x", TextFile::Bytes(b"a\nb\n"), TextFile::Bytes(b"a\nc\n"));
        assert_eq!(text_change(&edit), (1, 1, false));
        assert!(Patch::parse(edit.as_bytes()).complete);
        let binary = text_diff("x", TextFile::Bytes(b"a\0"), TextFile::Bytes(b"b\0"));
        assert_eq!(text_change(&binary), (0, 0, true));
        assert_eq!(
            text_diff("x", TextFile::Bytes(b"a"), TextFile::Bytes(b"a")),
            ""
        );
        let odd = text_diff("q\"\t", TextFile::Absent, TextFile::Bytes(b"a\n"));
        assert!(odd.contains("+++ \"b/q\\\"\\t\"\n"), "{odd}");
    }
}
