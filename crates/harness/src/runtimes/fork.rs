//! A copy of a conversation whose external runtime copies its own part too.
use crate::{
    NativeEngine,
    engine::{first_unseen, relock},
};
use aidex_native_sessions::*;
use serde_json::Value;

/// The reference of `source` that a copy with this `fork`'s configuration and
/// history can go on from.
fn copied_from<'a>(source: &'a SessionDetail, fork: &SessionDetail) -> Option<&'a Value> {
    let (old, new) = (&source.configuration, &fork.configuration);
    let same = old.runtime_id == new.runtime_id
        && old.workspace_id == new.workspace_id
        && old.mode == new.mode
        // The runtime has them in its own conversation.
        && old.instructions == new.instructions
        && source.messages.len() == fork.messages.len();
    let fresh = fork.runs.is_empty() && fork.runtime_ref.is_none();
    let reference = source.runtime_ref.as_ref();
    let reference = reference.filter(|reference| is_resumable_reference(reference))?;
    // It has every message, and no turn that it could still change.
    let whole = first_unseen(source, Some(reference), None) == Some(source.messages.len())
        && !source.runs.iter().any(|run| run.status.active());
    (same && fresh && whole).then_some(reference)
}
impl NativeEngine {
    /// Have the external runtime of `source` copy its own conversation for
    /// `fork`, a conversation [`SessionStore::fork`] made of `source`, so that
    /// `fork` goes on with all the runtime knows. Returns whether it does.
    /// Otherwise its first turn starts with the text of the conversation: when
    /// the runtime keeps no copies, `fork` runs on another one or in another
    /// workspace, or the copy failed.
    pub fn fork_runtime(&self, source: &str, fork: &str) -> Result<bool, StoreError> {
        let (source, copy) = (self.store.get(source)?, self.store.get(fork)?);
        let Some(reference) = copied_from(&source, &copy) else {
            return Ok(false);
        };
        let runtime = copy.configuration.runtime_id.as_deref();
        let runtime = runtime.and_then(|id| relock(&self.runtimes).get(id).cloned());
        let Some(runtime) = runtime.filter(|runtime| runtime.capabilities().fork) else {
            return Ok(false);
        };
        let Ok(reference) = runtime.fork(reference, fork) else {
            return Ok(false);
        };
        let saved = self.store.update(fork, |fork| {
            // It can have begun meanwhile, or been changed.
            if copied_from(&source, fork).is_none() {
                return Err("the conversation has begun".into());
            }
            fork.runtime_ref = Some(reference.clone());
            Ok(())
        });
        if saved.is_err() {
            runtime.forget(&reference);
        }
        Ok(saved.is_ok())
    }
}
