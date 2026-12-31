//! Human-readable approval cards and lists (`--json` prints the records).

use aidexd::methods::approvals::{ApprovalRecord, ApprovalState};
use serde::Serialize;

/// The wire name of a serializable enum value (`"low"`, `"once"`, ...).
fn name<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        Ok(other) => other.to_string(),
        Err(_) => "?".into(),
    }
}

/// Whether a terminal draws `ch` as something other than itself: controls, line
/// separators, and characters that draw nothing or a blank.
fn unseen(ch: char) -> bool {
    ch.is_control()
        || (ch.is_whitespace() && ch != ' ')
        || matches!(
            u32::from(ch),
            // Unicode's format characters (Cf) and those it says to draw as nothing.
            0x00AD
                | 0x034F
                | 0x0600..=0x0605
                | 0x061C
                | 0x06DD
                | 0x070F
                | 0x0890..=0x0891
                | 0x08E2
                | 0x115F..=0x1160
                | 0x17B4..=0x17B5
                | 0x180B..=0x180F
                | 0x200B..=0x200F
                | 0x202A..=0x202E
                | 0x2060..=0x206F
                | 0x2800
                | 0x3164
                | 0xFE00..=0xFE0F
                | 0xFEFF
                | 0xFFA0
                | 0xFFF0..=0xFFFC
                | 0x110BD
                | 0x110CD
                | 0x13430..=0x1343F
                | 0x1BCA0..=0x1BCA3
                | 0x1D159
                | 0x1D173..=0x1D17A
                | 0xE0000..=0xE0FFF
        )
}

/// One line of a request as plain text, with every character that cannot be seen as a
/// code such as `[U+00A0]`, like the desktop's `visibleName`. Tabs stay.
pub fn plain(line: &str) -> String {
    line.chars().fold(String::new(), |mut shown, ch| {
        if ch != '\t' && unseen(ch) {
            shown.push_str(&format!("[U+{:04X}]", u32::from(ch)));
        } else {
            shown.push(ch);
        }
        shown
    })
}

/// The summary of `record`, for the messages about it.
pub fn summary(record: &ApprovalRecord) -> String {
    plain(&record.card.summary)
}

fn state(record: &ApprovalRecord) -> String {
    match &record.state {
        ApprovalState::Pending => format!("pending until {}", record.card.expires_at.as_str()),
        ApprovalState::Approved { scope, by, at } => {
            let used = if record.consumed_at.is_some() {
                ", executed"
            } else {
                ""
            };
            let grant = match &record.grant {
                Some(grant) if grant.active => {
                    format!(", session grant active until {}", grant.expires_at.as_str())
                }
                Some(_) => ", session grant expired".to_owned(),
                None => String::new(),
            };
            format!("approved {scope} by {by} at {}{used}{grant}", at.as_str())
        }
        ApprovalState::Denied { by, at } => format!("denied by {by} at {}", at.as_str()),
        ApprovalState::Expired { at } => format!("expired at {}", at.as_str()),
        ApprovalState::Revoked { by, at, reason } => match reason {
            Some(reason) => format!("revoked by {by} at {} ({reason})", at.as_str()),
            None => format!("revoked by {by} at {}", at.as_str()),
        },
        ApprovalState::Cancelled { at, reason } => match reason {
            Some(reason) => format!("cancelled at {} ({reason})", at.as_str()),
            None => format!("cancelled at {}", at.as_str()),
        },
    }
}

pub fn list(records: &[ApprovalRecord]) {
    if records.is_empty() {
        println!("No approvals.");
        return;
    }
    for line in records.iter().flat_map(entry) {
        println!("{line}");
    }
}

/// The two lines of `record` in a list.
fn entry(record: &ApprovalRecord) -> [String; 2] {
    let what = format!(
        "{}  {:<9} {:<10} {}",
        record.approval_id,
        name(&record.status()),
        record.card.tool_id,
        record.card.summary
    );
    [plain(&what), plain(&format!("    {}", state(record)))]
}

/// The card of `record`, each line [`plain`].
fn lines(record: &ApprovalRecord) -> Vec<String> {
    let card = &record.card;
    let mut out = vec![
        format!("{} wants to run `{}`:", card.requester, card.tool_id),
        String::new(),
        format!("  {}", card.summary),
        String::new(),
        format!("Effect:     {}", card.effect),
        format!(
            "Workspace:  {} ({})",
            card.workspace_name, card.workspace_id
        ),
        format!("Session:    {}", card.session_id),
        format!(
            "Risk:       {} (runs at least `{}` sandboxed)",
            name(&card.risk),
            card.sandbox
        ),
        format!("Policy:     {} ({})", card.reason, card.rule),
    ];
    if let Some(command) = &card.command {
        out.push(format!("Command:    {command}"));
    }
    if let Some(arguments) = &card.arguments {
        out.push(format!("Arguments:  {arguments}"));
    }
    if !card.targets.is_empty() {
        out.push(format!("Targets:    {}", card.targets.join(", ")));
    }
    for secret in &card.secrets {
        out.push(format!(
            "Secret:     `{}` for {} (value never shown)",
            secret.secret_name, secret.consumer
        ));
    }
    let scopes: Vec<String> = card.scope_options.iter().map(ToString::to_string).collect();
    out.push(format!("Scope:      {}", scopes.join(" or ")));
    if let Some(grant) = &card.session_grant {
        out.push(format!("  session:  {grant}"));
    }
    out.push(format!("Expires:    {}", card.expires_at.as_str()));
    out.push(format!("State:      {}", state(record)));
    for warning in &card.warnings {
        out.push(format!("Warning:    {warning}"));
    }
    if let Some(diff) = &card.diff_preview {
        out.push(String::new());
        out.push(format!(
            "Diff: {} file(s), +{} −{}{}",
            diff.files.len() as u64 + diff.files_omitted,
            diff.additions,
            diff.deletions,
            if diff.files_omitted > 0 {
                format!(" ({} not shown)", diff.files_omitted)
            } else {
                String::new()
            }
        ));
        for file in &diff.files {
            out.push(format!(
                "  {} {} (+{} −{}){}",
                file.kind,
                file.path,
                file.additions,
                file.deletions,
                if file.binary { " binary" } else { "" }
            ));
            if let Some(unified) = &file.unified {
                out.extend(unified.lines().map(|line| format!("    {line}")));
            }
            if file.truncated {
                out.push("    [diff truncated]".into());
            }
        }
    }
    out.push(String::new());
    out.push(format!(
        "Approve: aidex approve {}{}   Deny: aidex deny {}",
        record.approval_id,
        if card.session_grant.is_some() {
            " [--session]"
        } else {
            ""
        },
        record.approval_id
    ));
    out.iter().map(|line| plain(line)).collect()
}

pub fn card(record: &ApprovalRecord) {
    for line in lines(record) {
        println!("{line}");
    }
}

pub fn card_to_stderr(record: &ApprovalRecord) {
    for line in lines(record) {
        eprintln!("{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// Characters no line of a card may contain as they are.
    const UNSEEN: &str =
        "\u{1b}[2J\r\n\u{7}\u{7f}\u{9b}1A\u{202e}\u{2066}\u{200b}\u{2028}\u{a0}\u{e0041}";

    /// A request that has `UNSEEN` in every text it can hold.
    fn record(state: Value) -> ApprovalRecord {
        let text = |label: &str| format!("{label}{UNSEEN}end");
        let at = "2026-01-01T00:00:00.000Z";
        serde_json::from_value(json!({
            "approval_id": "apr_1", "session_id": "ses_1", "workspace_id": "wsp_1",
            "call_id": "call_1", "tool_id": text("tool"), "state": state,
            "intent_fingerprint": "fingerprint",
            "card": {
                "approval_id": "apr_1", "requester": {"origin": {"kind": "agent"}},
                "tool_id": text("tool"), "action": "fs.write", "summary": text("summary"),
                "effect": text("effect"), "workspace_id": "wsp_1",
                "workspace_name": text("workspace"), "session_id": "ses_1", "risk": "low",
                "scope_options": ["once"], "created_at": at, "expires_at": at,
                "rule": text("rule"), "reason": text("reason"), "sandbox": "brokered",
                "targets": [text("target")], "command": text("command"),
                "arguments": text("arguments"),
                "secrets": [{"secret_name": text("secret"), "consumer": text("consumer")}],
                "session_grant": text("grant"), "warnings": [text("warning")],
                "diff_preview": {
                    "files": [{
                        "path": text("path"), "kind": "created", "additions": 1,
                        "deletions": 0, "unified": text("+\tdiff"), "binary": false,
                        "truncated": false,
                    }],
                    "files_omitted": 0, "additions": 1, "deletions": 0,
                },
            },
        }))
        .unwrap()
    }

    fn assert_plain(line: &str) {
        let raw = |ch: &char| !ch.is_ascii_graphic() && *ch != '\t' && UNSEEN.contains(*ch);
        assert_eq!(line.chars().find(raw), None, "{line:?}");
    }

    #[test]
    fn every_line_about_a_request_is_plain_text() {
        let asked = record(json!({"status": "pending"}));
        let card = lines(&asked);
        card.iter().for_each(|line| assert_plain(line));
        let card = card.join("\n");
        for label in [
            "tool",
            "summary",
            "effect",
            "workspace",
            "rule",
            "reason",
            "target",
            "command",
            "arguments",
            "secret",
            "consumer",
            "grant",
            "warning",
            "path",
            "+\tdiff",
        ] {
            assert!(
                card.contains(&format!("{label}[U+001B][2J")),
                "{label}: {card}"
            );
        }
        assert!(card.contains("[U+202E][U+2066][U+200B][U+2028][U+00A0][U+E0041]end"));

        let at = "2026-01-01T00:00:00.000Z";
        let reason = format!("why{UNSEEN}");
        let ended = record(json!({"status": "cancelled", "at": at, "reason": reason}));
        for line in entry(&asked).iter().chain(&entry(&ended)) {
            assert_plain(line);
        }
        assert!(entry(&ended)[1].contains("why[U+001B]"));
        assert_plain(&summary(&asked));
    }

    #[test]
    fn ordinary_text_is_shown_as_it_is() {
        for text in [
            "git push origin main",
            "+\tlet größe = \"日本語 −1\"; // ok",
        ] {
            assert_eq!(plain(text), text);
        }
    }
}
