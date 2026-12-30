//! The images of a turn's messages. OMP leaves them out without a word when its
//! model does not read images, so AiDEX looks at the model first.
use crate::state::error;
use aidex_native_sessions::{RuntimeError, RuntimeRequest};
use aidex_providers::{ChatMessage, ContentPart, Role};
use base64::Engine as _;
use serde_json::{Value, json};

/// Most bytes of a prompt with images: those the harness lets one request have,
/// in base64, and its text.
pub(super) const MOST_BYTES: usize = 32 * 1024 * 1024;

/// Whether `model`, as OMP describes it, reads images.
pub(super) fn read_by(model: &Value) -> Option<bool> {
    let kinds = model["input"].as_array()?;
    Some(kinds.iter().any(|kind| kind == "image"))
}
/// The images OMP gets with the turn, in the order of the messages.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Images {
    pub sent: Vec<Value>,
    /// Messages before the turn's own had some, which the model cannot read.
    pub left_out: bool,
}
impl Images {
    /// Those of `r`, for a model that `reads` images, or may do so. A turn whose
    /// own message has an image that nobody would see does not begin.
    pub fn of(r: &RuntimeRequest, reads: Option<bool>) -> Result<Self, RuntimeError> {
        let some = |message: &ChatMessage| message.parts.iter().any(ContentPart::is_image);
        if reads == Some(false) {
            let own = r.messages.iter().rfind(|m| m.role == Role::User);
            if own.is_some_and(some) {
                return Err(error(
                    RuntimeError::IMAGES_UNSUPPORTED,
                    "The selected model cannot read images. Choose one that can, or send the \
                     message without them.",
                ));
            }
            return Ok(Self {
                sent: vec![],
                left_out: r.messages.iter().any(some),
            });
        }
        let image = |part: &ContentPart| match part {
            ContentPart::Image { mime, data } => {
                let data = base64::engine::general_purpose::STANDARD.encode(data);
                Some(json!({"type":"image","data":data,"mimeType":mime}))
            }
            ContentPart::Pdf { .. } => None,
        };
        let parts = r.messages.iter().flat_map(|message| &message.parts);
        Ok(Self {
            sent: parts.filter_map(image).collect(),
            left_out: false,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use aidex_native_sessions::{Mode, PermissionMode, RuntimeOperation};
    fn request(messages: Vec<ChatMessage>) -> RuntimeRequest {
        RuntimeRequest {
            session_id: "session".into(),
            run_id: "run".into(),
            parent_run_id: None,
            operation: RuntimeOperation::Start,
            mode: Mode::Agent,
            workspace: None,
            permission_mode: PermissionMode::FullAccess,
            instructions: String::new(),
            model: None,
            messages,
            max_steps: 1,
            max_tokens: 1,
            runtime_ref: None,
            approvals: vec![],
        }
    }
    fn message(text: &str, images: &[&'static [u8]]) -> ChatMessage {
        let mut message = ChatMessage::user(text);
        let part = |bytes: &&'static [u8]| ContentPart::image("image/png", *bytes);
        message.parts = images.iter().map(part).collect();
        message
    }
    #[test]
    fn a_model_gets_the_images_it_reads_and_no_turn_begins_without_its_own() {
        let both = request(vec![message("a", &[b"one", b"two"]), message("b", &[b"3"])]);
        let sent = json!([
            {"type": "image", "data": "b25l", "mimeType": "image/png"},
            {"type": "image", "data": "dHdv", "mimeType": "image/png"},
            {"type": "image", "data": "Mw==", "mimeType": "image/png"},
        ]);
        // An OMP that does not say what its model reads gets them too.
        for reads in [Some(true), None] {
            let images = Images::of(&both, reads).unwrap();
            assert_eq!((json!(images.sent), images.left_out), (sent.clone(), false));
        }
        let refused = Images::of(&both, Some(false)).unwrap_err();
        assert_eq!(refused.code, RuntimeError::IMAGES_UNSUPPORTED);
        let earlier = request(vec![message("a", &[b"one"]), message("b", &[])]);
        let images = Images::of(&earlier, Some(false)).unwrap();
        assert_eq!((images.sent.len(), images.left_out), (0, true));
        let none = Images::of(&request(vec![message("a", &[])]), Some(false));
        assert_eq!(none.unwrap(), Images::default());
    }
    #[test]
    fn a_model_says_whether_it_reads_images() {
        for (model, reads) in [
            (json!({"input": ["text", "image"]}), Some(true)),
            (json!({"input": ["text"]}), Some(false)),
            (json!({"id": "older"}), None),
        ] {
            assert_eq!(read_by(&model), reads, "{model}");
        }
    }
}
