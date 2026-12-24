//! Finding conversations by their titles and message text. Histories are
//! opened one at a time and searched in memory; nothing is indexed or written,
//! and a locked vault finds nothing.
use crate::{SessionStore, SessionSummary, StoreError};
use aidex_providers::Role;
use aidex_vault::VaultState;
use rusqlite::params;
use serde::Serialize;

pub const MAX_SEARCH_QUERY_CHARS: usize = 256;
/// Most conversations one page opens.
const SCAN_SESSIONS: usize = 200;
/// Most conversations one page looks at, counting those a filter passes over.
const LOOK_SESSIONS: usize = 1000;
/// A page stops opening conversations once it has read this much.
const SCAN_BYTES: u64 = 32 * 1024 * 1024;
const SNIPPET_BEFORE: usize = 40;
const SNIPPET_CHARS: usize = 160;

#[derive(Clone, Debug, Default)]
pub struct SearchRequest {
    pub query: String,
    /// `next_cursor` of the page before.
    pub cursor: Option<String>,
    pub limit: usize,
    /// Only archived conversations, or only the others; both when absent.
    pub archived: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
pub struct SearchMatch {
    #[serde(flatten)]
    pub session: SessionSummary,
    pub title_match: bool,
    /// The first message that holds the text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_index: Option<usize>,
    /// The text around it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snippet: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct SearchPage {
    pub matches: Vec<SearchMatch>,
    /// Continues the search; absent once every conversation was looked at. A
    /// page can hold no match and still have one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    pub locked: bool,
}

impl SessionStore {
    /// One page of conversations holding `query`, ignoring case, newest first.
    pub fn search(&self, request: &SearchRequest) -> Result<SearchPage, StoreError> {
        let query = request.query.trim();
        if query.is_empty() || query.chars().count() > MAX_SEARCH_QUERY_CHARS {
            return Err("invalid: a search is 1-256 characters".into());
        }
        let needle: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
        match self.scan(request, &needle) {
            // Locked before or during the scan: what was found is not told.
            _ if self.vault.status().state != VaultState::Unlocked => Ok(SearchPage {
                locked: true,
                ..Default::default()
            }),
            page => page,
        }
    }

    fn scan(&self, request: &SearchRequest, needle: &[char]) -> Result<SearchPage, StoreError> {
        let mut page = SearchPage::default();
        if self.vault.status().state != VaultState::Unlocked {
            return Ok(page);
        }
        // Ids sort by creation time and every later one is smaller.
        let ids = {
            let db = self.db.lock().map_err(|_| "session store poisoned")?;
            let mut statement = db
                .prepare(
                    "SELECT id,length(payload) FROM sessions WHERE ?1 IS NULL OR id<?1
                     ORDER BY id DESC",
                )
                .map_err(|e| e.to_string())?;
            statement
                .query_map(params![request.cursor], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, u64>(1)?))
                })
                .and_then(Iterator::collect::<Result<Vec<_>, _>>)
                .map_err(|e| e.to_string())?
        };
        let (mut scanned, mut bytes) = (0, 0);
        for (position, (id, size)) in ids.iter().enumerate() {
            // The store is free between conversations, so runs keep saving.
            // One that cannot be read (deleted, damaged) is left out.
            let reads = self.body_reads();
            let summary = self.summary(id).ok();
            // Without a list record, telling what it is read its history.
            if self.body_reads() > reads {
                bytes += size;
            }
            let found = summary
                .filter(|s| {
                    request
                        .archived
                        .is_none_or(|wanted| s.archived_at.is_some() == wanted)
                })
                .and_then(|session| {
                    scanned += 1;
                    bytes += size;
                    self.matching(session, needle)
                });
            page.matches.extend(found);
            if page.matches.len() >= request.limit.max(1)
                || scanned >= SCAN_SESSIONS
                || position + 1 >= LOOK_SESSIONS
                || bytes >= SCAN_BYTES
            {
                page.next_cursor = (position + 1 < ids.len()).then(|| id.clone());
                break;
            }
        }
        Ok(page)
    }

    fn matching(&self, session: SessionSummary, needle: &[char]) -> Option<SearchMatch> {
        let title_match = session
            .title
            .as_deref()
            .is_some_and(|title| find(title, needle).is_some());
        let detail = self.get(&session.id).ok()?;
        let message = detail
            .messages
            .iter()
            .enumerate()
            .filter(|(_, m)| matches!(m.role, Role::User | Role::Assistant))
            .find_map(|(index, m)| {
                find(&m.content, needle).map(|at| (index, snippet(&m.content, at)))
            });
        (title_match || message.is_some()).then(|| {
            let (message_index, snippet) = message.unzip();
            SearchMatch {
                session,
                title_match,
                message_index,
                snippet,
            }
        })
    }
}

/// The byte offset of the first place `text` holds `needle` (lowercase),
/// ignoring case.
fn find(text: &str, needle: &[char]) -> Option<usize> {
    let first = *needle.first()?;
    text.char_indices()
        .filter(|(_, c)| c.to_lowercase().next() == Some(first))
        .map(|(at, _)| at)
        .find(|&at| {
            let mut rest = text[at..].chars().flat_map(char::to_lowercase);
            needle.iter().all(|wanted| rest.next() == Some(*wanted))
        })
}

/// One line of `text` around byte `at`.
fn snippet(text: &str, at: usize) -> String {
    let start = text[..at]
        .char_indices()
        .rev()
        .nth(SNIPPET_BEFORE - 1)
        .map_or(0, |(i, _)| i);
    let mut rest = text[start..].chars();
    let cut: String = rest.by_ref().take(SNIPPET_CHARS).collect();
    let mut line = cut.split_whitespace().collect::<Vec<_>>().join(" ");
    if start > 0 {
        line.insert(0, '…');
    }
    if rest.next().is_some() {
        line.push('…');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn needle(text: &str) -> Vec<char> {
        text.chars().flat_map(char::to_lowercase).collect()
    }

    #[test]
    fn text_is_found_ignoring_case_and_cut_on_characters() {
        assert_eq!(find("Ünïcode ÄPFEL pie", &needle("äpfel")), Some(10));
        assert_eq!(find("apple", &needle("apples")), None);
        let text = format!("{}NEEDLE\n{}", "é".repeat(300), "ü".repeat(300));
        let line = snippet(&text, find(&text, &needle("needle")).unwrap());
        assert!(line.starts_with('…') && line.ends_with('…'));
        assert!(line.contains("NEEDLE ü"));
        assert!(line.chars().count() <= SNIPPET_CHARS + 2);
    }
}
