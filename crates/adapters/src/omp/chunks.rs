//! Protocol version 2 sends a frame above OMP's 1 MiB line limit as a run of
//! `rpc_chunk` lines, each carrying a base64 part of its JSON text.
use crate::state::error;
use aidex_native_sessions::RuntimeError;
use base64::Engine as _;
use serde_json::Value;
/// The largest frame OMP splits (`maxReassembledFrameBytes`).
const MAX_JOINED: u64 = 64 * 1024 * 1024;
#[derive(Default)]
pub(super) struct Chunks {
    partial: Option<Partial>,
}
struct Partial {
    id: String,
    count: u64,
    length: u64,
    next: u64,
    bytes: Vec<u8>,
}
fn broken() -> RuntimeError {
    error("protocol_error", "OMP sent a broken chunked frame")
}
impl Chunks {
    /// Any other frame arrived: OMP never interrupts a run of chunks.
    pub fn idle(&self) -> Result<(), RuntimeError> {
        if self.partial.is_some() {
            return Err(broken());
        }
        Ok(())
    }
    /// Take the next chunk; the last one returns the whole frame.
    pub fn push(&mut self, chunk: &Value) -> Result<Option<Value>, RuntimeError> {
        let number = |name: &str| chunk[name].as_u64().ok_or_else(broken);
        let id = chunk["chunkId"].as_str().ok_or_else(broken)?;
        let (index, count, length) = (number("index")?, number("count")?, number("byteLength")?);
        if length > MAX_JOINED {
            return Err(error("output_limit", "OMP sent a frame above 64 MiB"));
        }
        let mut partial = match self.partial.take() {
            Some(partial) => partial,
            None => Partial {
                id: id.to_owned(),
                count,
                length,
                next: 0,
                bytes: vec![],
            },
        };
        if partial.id != id
            || partial.count != count
            || partial.length != length
            || partial.next != index
            || index >= count
        {
            return Err(broken());
        }
        base64::engine::general_purpose::STANDARD
            .decode_vec(
                chunk["data"].as_str().ok_or_else(broken)?,
                &mut partial.bytes,
            )
            .map_err(|_| broken())?;
        partial.next += 1;
        let joined = partial.bytes.len() as u64;
        if joined > length {
            return Err(broken());
        }
        if partial.next < count {
            self.partial = Some(partial);
            return Ok(None);
        }
        if joined != length {
            return Err(broken());
        }
        serde_json::from_slice(&partial.bytes)
            .ok()
            .filter(Value::is_object)
            .map(Some)
            .ok_or_else(broken)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn split(text: &str, parts: usize) -> Vec<Value> {
        let size = text.len().div_ceil(parts);
        text.as_bytes()
            .chunks(size)
            .enumerate()
            .map(|(index, part)| {
                json!({
                    "type": "rpc_chunk",
                    "chunkId": "c1",
                    "index": index,
                    "count": parts,
                    "byteLength": text.len(),
                    "data": base64::engine::general_purpose::STANDARD.encode(part),
                })
            })
            .collect()
    }
    #[test]
    fn a_frame_is_joined_from_its_chunks() {
        // Split inside a multi-byte character.
        let whole = json!({"type":"response","data":"grüße ".repeat(9)});
        let mut chunks = Chunks::default();
        let parts = split(&whole.to_string(), 4);
        for part in &parts[..3] {
            assert_eq!(chunks.push(part).unwrap(), None);
            assert!(chunks.idle().is_err());
        }
        assert_eq!(chunks.push(&parts[3]).unwrap(), Some(whole.clone()));
        chunks.idle().unwrap();
        // The next frame starts over.
        let joined = parts.iter().filter_map(|part| chunks.push(part).unwrap());
        assert_eq!(joined.collect::<Vec<_>>(), [whole]);
    }
    #[test]
    fn a_broken_run_of_chunks_is_refused() {
        let parts = split(&json!({"type":"response"}).to_string(), 3);
        let change = |index: usize, name: &str, value: Value| {
            let mut parts = parts.clone();
            parts[index][name] = value;
            parts
        };
        let mut skipped = parts.clone();
        skipped.remove(1);
        for (case, parts) in [
            ("skipped", skipped),
            ("starts late", parts[1..].to_vec()),
            ("other id", change(1, "chunkId", json!("c2"))),
            ("other count", change(1, "count", json!(4))),
            ("other length", change(2, "byteLength", json!(9))),
            ("not base64", change(1, "data", json!("*"))),
            ("too long", change(2, "data", json!("AAAAAAAAAAAAAAAAAAAA"))),
            ("too short", change(2, "data", json!(""))),
            ("not an object", split("[1,2,3]", 2)),
        ] {
            let mut chunks = Chunks::default();
            let error = parts
                .iter()
                .find_map(|part| chunks.push(part).err())
                .unwrap_or_else(|| panic!("{case}"));
            assert_eq!(error.code, "protocol_error", "{case}");
        }
        let huge = change(0, "byteLength", json!(MAX_JOINED + 1));
        assert_eq!(
            Chunks::default().push(&huge[0]).unwrap_err().code,
            "output_limit"
        );
    }
}
