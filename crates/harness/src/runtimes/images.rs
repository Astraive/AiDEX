//! The images of a conversation, for an external runtime that takes them. It
//! gets the image itself, as a native model does. Every other file, and an
//! image there is no room for, is a line that says so.
use crate::{
    NativeEngine,
    attachments::{
        Entry, Gate, Selection, TurnAttachments, encoded, placeholder, select, unsupported,
    },
    engine::relock,
};
use aidex_native_sessions::*;
use aidex_providers::{ChatMessage, IMAGE_MIMES, ModelInput, PDF_PAGE_TOKENS, PartLimits};
use std::sync::Arc;

/// Most images of one request together, as base64. The runtime's process gets
/// them all in one line.
const REQUEST_BYTES: u64 = 20_000_000;
const LIMITS: PartLimits = PartLimits {
    max_request_encoded_bytes: REQUEST_BYTES,
    max_image_bytes: MAX_IMAGE_BYTES as u64,
    max_pdf_bytes: 0,
    max_image_edge_px: None,
    max_images_per_message: None,
    max_pdfs_per_message: Some(0),
    max_pdf_pages_per_request: Some(0),
    max_images_per_request: Some(100),
    many_images: None,
    pdf_page_tokens: PDF_PAGE_TOKENS,
};

/// What each of a turn's attachments becomes for `runtime`.
fn chosen(
    turn: &TurnAttachments,
    runtime: &str,
    fetch: &mut dyn FnMut(&AttachmentMeta) -> Option<Arc<[u8]>>,
) -> Selection {
    let is_image = |meta: &AttachmentMeta| meta.kind == AttachmentKind::Image;
    let mut images = turn.clone();
    for metas in images.by_position.values_mut() {
        metas.retain(is_image);
    }
    let gate = Gate {
        model: runtime,
        input: ModelInput {
            images: true,
            pdf: false,
        },
        limits: Some(LIMITS),
        accepts: &|_| true,
        accepts_mime: &|mime| IMAGE_MIMES.contains(&mime),
    };
    let mut selection = select(&images, &gate, "", false, fetch);
    for (position, metas) in &turn.by_position {
        let mut images = selection.messages.remove(position).into_iter().flatten();
        let entry = |meta: &AttachmentMeta| {
            if is_image(meta)
                && let Some(image) = images.next()
            {
                return image;
            }
            let why = format!("{runtime} can receive images, but no other files");
            Entry {
                name: meta.name.clone(),
                kind: meta.kind,
                choice: placeholder(meta.kind, &meta.name, &why),
            }
        };
        let entries = metas.iter().map(entry).collect();
        selection.messages.insert(*position, entries);
    }
    selection
}

impl NativeEngine {
    /// Refuse a new message whose attachments the conversation's runtime does
    /// not take, before anything is stored.
    pub(crate) fn check_runtime_attachments(
        &self,
        s: &SessionDetail,
        ids: &[String],
    ) -> Result<(), String> {
        let runtime = self.runtime_for(&s.configuration)?;
        if !runtime.capabilities().images {
            return Err(unsupported(
                "Attachments work with AiDEX native models; this runtime cannot receive files yet.",
            ));
        }
        let name = runtime.descriptor().name;
        let metas = self.store.staged_attachments(&s.id, ids)?;
        if metas.iter().any(|meta| meta.kind != AttachmentKind::Image) {
            return Err(unsupported(format!(
                "{name} can receive images, but no other files yet. Remove the other files."
            )));
        }
        let bytes: u64 = metas.iter().map(|meta| encoded(meta.size)).sum();
        if bytes > REQUEST_BYTES {
            return Err(unsupported(format!(
                "These images are too large for one message to {name}: it can have at most {} MB of \
                 them.",
                REQUEST_BYTES / 4 * 3 / 1_000_000
            )));
        }
        // An open session knows its model. While a turn runs, nothing new
        // starts anyway.
        let known = relock(&self.sessions).get(&s.id).cloned();
        if let Some((id, session)) = known
            && s.configuration.runtime_id.as_ref() == Some(&id)
            && !s.runs.iter().any(|run| run.status.active())
        {
            let _ = session.set_model(&s.configuration.model_id);
            if !session.capabilities().images {
                return Err(unsupported(
                    "The selected model can't read images. Pick one that can or remove the images.",
                ));
            }
        }
        Ok(())
    }
    /// Put the attachments of `run`'s conversation into `messages` (its
    /// transcript) as `runtime` can take them.
    pub(super) fn attach_for(
        &self,
        runtime: &dyn RuntimeExecutor,
        s: &SessionDetail,
        run: &Run,
        messages: &mut [ChatMessage],
    ) -> Result<(), String> {
        let turn = self.turn_attachments(s, run)?;
        if turn.is_empty() {
            return Ok(());
        }
        let name = runtime.descriptor().name;
        if !runtime.capabilities().images {
            crate::attachments::placeholders_only(messages, &turn, &name);
            return Ok(());
        }
        let mut fetch = |meta: &AttachmentMeta| self.attachment_data(&run.id, meta);
        let selection = chosen(&turn, &name, &mut fetch);
        crate::attachments::apply(messages, 0, selection);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn meta(name: &str, kind: AttachmentKind, size: u64) -> AttachmentMeta {
        let mime = match kind {
            AttachmentKind::Image => "image/png",
            AttachmentKind::Pdf => "application/pdf",
            _ => "text/plain",
        };
        serde_json::from_value(serde_json::json!({
            "id": format!("att_{name}"), "session_id": "session_1", "name": name, "kind": kind,
            "mime": mime, "size": size, "sha256": "", "created_at": 0, "state": "sent",
        }))
        .unwrap()
    }
    #[test]
    fn the_newest_images_have_room_first_and_other_files_are_named() {
        let (image, pdf) = (AttachmentKind::Image, AttachmentKind::Pdf);
        let megabytes = |n: u64| n * 1_000_000;
        let turn = TurnAttachments {
            run_id: "run_1".into(),
            own: Some(4),
            by_position: BTreeMap::from([
                (0, vec![meta("oldest", image, megabytes(3))]),
                (
                    2,
                    (0..3)
                        .map(|n| meta(&format!("old{n}"), image, megabytes(3)))
                        .collect(),
                ),
                (
                    4,
                    vec![
                        meta("first", image, megabytes(3)),
                        meta("notes", pdf, 10),
                        meta("last", image, megabytes(3)),
                    ],
                ),
            ]),
        };
        let mut read = vec![];
        let selection = chosen(&turn, "Probe", &mut |meta| {
            read.push(meta.name.clone());
            // As many bytes as it says it has.
            Some(vec![0; meta.size as usize].into())
        });
        // 20 MB in base64 are 15 MB of images: those of the message, and three.
        assert_eq!(read, ["first", "last", "old0", "old1", "old2"]);
        let mut messages: Vec<_> = (0..5).map(|n| ChatMessage::user(n.to_string())).collect();
        crate::attachments::apply(&mut messages, 0, selection);
        let parts: Vec<_> = messages.iter().map(|m| m.parts.len()).collect();
        assert_eq!(parts, [0, 0, 3, 0, 2]);
        assert!(messages[0].content.contains("does not fit"));
        let own: Vec<_> = messages[4].content.lines().collect();
        assert_eq!(
            own,
            [
                "4",
                "",
                "[Attachment 1: image \"first\"]",
                "[Attached PDF \"notes\" is not shown: Probe can receive images, but no other files]",
                "[Attachment 2: image \"last\"]",
            ]
        );
    }
}
