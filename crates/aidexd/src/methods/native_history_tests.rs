use super::*;
use crate::{
    errors::ErrorCode,
    lifecycle::ShutdownSignal,
    router::{CallContext, ClientInfo},
};
use aidex_vault::{KdfParams, SecretString};
use serde_json::json;

const APPROVAL: &str = "approval_01J9Z0000000000000000000AA";
const WITHOUT_PREVIEW: &str = "approval_01J9Z0000100000000000000AA";
const PASSPHRASE: &str = "fixture-passphrase";
/// The most one page holds.
const PAGE_BYTES: usize = 64 * 1024;

struct Harness {
    _drive: tempfile::TempDir,
    services: Arc<Services>,
    session: String,
    router: Router,
    ctx: CallContext,
}

impl Harness {
    /// A drive with one conversation that holds two pending approvals:
    /// `APPROVAL` for `arguments` and `preview`, and one without a preview.
    fn new(arguments: Value, preview: Value) -> Self {
        let drive = crate::services::testing::temp_drive();
        let shutdown = ShutdownSignal::new();
        let services = Arc::new(Services::open(drive.path(), shutdown.clone()).unwrap());
        services
            .vault()
            .set_kdf_params(KdfParams::new(8, 1, 1).unwrap());
        services
            .vault()
            .init(&SecretString::from(PASSPHRASE.to_owned()), false)
            .unwrap();
        let store = services.native().store();
        let configuration = json!({"provider_id": "fixture", "model_id": "small"});
        let session = store
            .create(serde_json::from_value(configuration).unwrap())
            .unwrap()
            .id;
        let approval = |id: &str, arguments: Value| {
            json!({
                "id": id, "run_id": "run_fixture", "tool_name": "fs_write",
                "arguments": arguments, "fingerprint": format!("{id}-fingerprint"),
                "status": "pending",
            })
        };
        let without_preview = approval(WITHOUT_PREVIEW, json!({"path": "src/other.rs"}));
        let mut with_preview = approval(APPROVAL, arguments);
        with_preview["preview"] = preview;
        store
            .update(&session, |detail| {
                for value in [&with_preview, &without_preview] {
                    detail
                        .approvals
                        .push(serde_json::from_value(value.clone()).unwrap());
                }
                Ok(())
            })
            .unwrap();
        let mut router = Router::new();
        crate::methods::native::register(&mut router, &services).unwrap();
        crate::methods::vault::register(&mut router, &services).unwrap();
        Self {
            _drive: drive,
            services,
            session,
            router,
            ctx: CallContext::detached(ClientInfo::new("test", "1"), shutdown),
        }
    }

    fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.router.call(&self.ctx, method, params)
    }

    fn ok(&self, method: &str, params: Value) -> Value {
        self.call(method, params)
            .unwrap_or_else(|error| panic!("{method}: {error:?}"))
    }

    fn refused(&self, method: &str, params: Value) -> Option<ErrorCode> {
        self.call(method, params).unwrap_err().kind()
    }

    /// Every page of `method` for `APPROVAL`, each checked against the first.
    fn pages(&self, method: &str, limit: Option<usize>) -> Vec<String> {
        let mut pages = Vec::new();
        let mut offset = 0;
        let mut whole: Option<(Value, Value)> = None;
        loop {
            let mut params = json!({"id": APPROVAL, "offset": offset});
            if let Some(limit) = limit {
                params["limit"] = json!(limit);
            }
            let page = self.ok(method, params);
            let content = page["content"].as_str().unwrap().to_owned();
            assert!(content.len() <= limit.unwrap_or(PAGE_BYTES));
            assert_eq!(page["exists"], true);
            assert_eq!(page["offset"], offset);
            let facts = (page["total_bytes"].clone(), page["digest"].clone());
            assert_eq!(whole.get_or_insert_with(|| facts.clone()), &facts);
            offset += content.len();
            pages.push(content);
            assert_eq!(page["truncated"], !page["next_offset"].is_null());
            if page["next_offset"].is_null() {
                assert_eq!(page["total_bytes"], offset);
                return pages;
            }
            assert_eq!(page["next_offset"], offset);
        }
    }
}

/// A new file of `lines` lines in `fs_write` arguments and the diff its
/// approval shows. A line holds characters of one to four bytes.
fn large_write(lines: usize) -> (Value, Value) {
    let line = "aé漢🦀 fn main() {}\n";
    let arguments = json!({"path": "src/large.rs", "content": line.repeat(lines)});
    let unified = format!(
        "--- /dev/null\n+++ b/src/large.rs\n@@ -0,0 +1,{lines} @@\n{}",
        format!("+{line}").repeat(lines)
    );
    let preview = json!({
        "files": [{
            "path": "src/large.rs", "kind": "created", "additions": lines, "deletions": 0,
            "unified": unified, "binary": false, "truncated": false,
        }],
        "files_omitted": 0,
    });
    (arguments, preview)
}

#[test]
fn a_preview_over_a_mebibyte_is_returned_whole_in_pages() {
    let (_, preview) = large_write(42_000);
    let expected = preview.to_string();
    assert!(expected.len() > 1024 * 1024);
    let h = Harness::new(json!({"path": "src/large.rs"}), preview.clone());

    // What the list shows of it is cut, and says so.
    let list = h.ok("approval.list", json!({"status": "pending"}));
    assert_eq!(list["approvals"][0]["id"], APPROVAL);
    assert_eq!(list["approvals"][0]["preview_truncated"], true);
    assert_ne!(list["approvals"][0]["preview"], preview);

    let pages = h.pages("approval.preview", None);
    assert!(pages.len() > 16);
    let whole = pages.concat();
    assert!(whole == expected, "the pages join to the stored preview");
    assert_eq!(serde_json::from_str::<Value>(&whole).unwrap(), preview);
}

#[test]
fn no_page_of_a_preview_splits_a_character() {
    let (arguments, preview) = large_write(2);
    let expected = preview.to_string();
    let h = Harness::new(arguments.clone(), preview);
    // At each of these lengths some page would end inside a character.
    for limit in [4, 5, 7] {
        let pages = h.pages("approval.preview", Some(limit));
        assert_eq!(pages.concat(), expected, "pages of {limit} bytes");
        assert!(pages.iter().any(|page| page.len() < limit));
    }
    // The arguments page the same way.
    let pages = h.pages("approval.arguments", Some(7));
    assert_eq!(pages.concat(), arguments.to_string());

    // An offset inside a character or past the end is refused, for both.
    let inside = expected.find('漢').unwrap() + 1;
    for method in ["approval.preview", "approval.arguments"] {
        let past = json!({"id": APPROVAL, "offset": 10_000_000});
        assert_eq!(h.refused(method, past), Some(ErrorCode::InvalidParams));
    }
    let params = json!({"id": APPROVAL, "offset": inside});
    assert_eq!(
        h.refused("approval.preview", params),
        Some(ErrorCode::InvalidParams)
    );
}

#[test]
fn a_request_without_a_preview_returns_an_empty_page() {
    let (arguments, preview) = large_write(1);
    let h = Harness::new(arguments, preview);
    let page = h.ok("approval.preview", json!({"id": WITHOUT_PREVIEW}));
    assert_eq!(page["content"], "");
    assert_eq!(page["exists"], false);
    assert_eq!(page["total_bytes"], 0);
    assert_eq!(page["next_offset"], Value::Null);
    assert_eq!(page["truncated"], false);
}

#[test]
fn approval_content_refuses_unknown_fields_unknown_ids_and_a_locked_vault() {
    let (arguments, preview) = large_write(1);
    let h = Harness::new(arguments, preview);
    for method in ["approval.preview", "approval.arguments"] {
        let extra = json!({"id": APPROVAL, "run_id": "run_fixture"});
        assert_eq!(h.refused(method, extra), Some(ErrorCode::InvalidParams));
        assert_eq!(h.refused(method, json!({})), Some(ErrorCode::InvalidParams));
        assert_eq!(
            h.refused(method, json!({"id": "approval_unknown"})),
            Some(ErrorCode::NotFound)
        );
    }
    h.ok("vault.lock", Value::Null);
    for method in ["approval.preview", "approval.arguments"] {
        for id in [APPROVAL, WITHOUT_PREVIEW, "approval_unknown"] {
            assert_eq!(
                h.refused(method, json!({"id": id})),
                Some(ErrorCode::VaultLocked)
            );
        }
    }
    h.ok("vault.unlock", json!({"passphrase": PASSPHRASE}));
    assert_eq!(
        h.ok("approval.preview", json!({"id": APPROVAL}))["exists"],
        true
    );
}

#[test]
fn the_history_of_a_run_starts_with_what_was_said_before_it() {
    let h = Harness::new(json!({}), json!(null));
    let store = h.services.native().store();
    let mut runs = Vec::new();
    for (asked, said) in [("one", "1"), ("two", "2")] {
        let run = store.begin(&h.session, asked, asked, None).unwrap();
        store
            .update(&h.session, |s| {
                let reply = ChatMessage::assistant(said);
                s.messages.push(reply.clone());
                let run = s.runs.last_mut().unwrap();
                run.transcript.push(reply);
                run.status = aidex_native_sessions::RunStatus::Completed;
                Ok(())
            })
            .unwrap();
        runs.push(run.id);
    }
    for (run, expected) in runs
        .iter()
        .zip([&["one", "1"][..], &["one", "1", "two", "2"]])
    {
        let page = h.ok("history.list", json!({"run_id": run}));
        let messages = page["messages"].as_array().unwrap();
        let told: Vec<_> = messages.iter().map(|m| &m["content"]).collect();
        assert_eq!(told, expected);
        let last = json!({"run_id": run, "index": expected.len() - 1});
        let read = h.ok("history.read", last);
        assert_eq!(read["content"], expected[expected.len() - 1]);
    }
}
