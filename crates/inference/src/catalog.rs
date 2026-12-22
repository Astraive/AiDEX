use crate::{Availability, InferenceError, ManagedModel, files, gguf};
use aidex_core::CancelToken;
use aidex_drive::DrivePaths;
use std::{fs, path::Path};

/// Names a model directory whose removal has started.
const REMOVED_PREFIX: &str = ".removed-";

pub(crate) fn validate_id(id: &str) -> Result<(), InferenceError> {
    if id.len() != 66
        || !id.starts_with("m-")
        || !id[2..]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(InferenceError::Invalid("invalid managed model id".into()));
    }
    Ok(())
}
pub(crate) fn relative(paths: &DrivePaths, path: &Path) -> Result<String, InferenceError> {
    Ok(path
        .strip_prefix(paths.root())
        .map_err(|_| InferenceError::Invalid("path outside selected drive".into()))?
        .to_string_lossy()
        .replace('\\', "/"))
}
pub(crate) fn list(paths: &DrivePaths) -> Result<Vec<ManagedModel>, InferenceError> {
    list_with_cancel(paths, &CancelToken::new())
}
/// Every installed model by name. An entry whose metadata cannot be used is
/// listed as corrupt, so it neither hides the other models nor becomes
/// impossible to remove.
pub(crate) fn list_with_cancel(
    paths: &DrivePaths,
    cancel: &CancelToken,
) -> Result<Vec<ManagedModel>, InferenceError> {
    let mut models = Vec::new();
    let dir = paths
        .ensure_dir(&paths.models())
        .map_err(|e| InferenceError::Io(e.to_string()))?;
    files::safe_path(&dir)?;
    for entry in fs::read_dir(dir)? {
        files::check_cancel(cancel)?;
        let entry = entry?;
        let id = entry.file_name().to_string_lossy().into_owned();
        if validate_id(&id).is_err() {
            // Staging and removal directories, originals, and other files.
            continue;
        }
        models.push(match installed(paths, &entry.path(), &id) {
            Ok(mut model) => {
                model.availability =
                    availability(&entry.path().join("model.gguf"), &model, cancel)?;
                model
            }
            Err(_) => unreadable(paths, &entry.path(), &id)?,
        });
    }
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}
/// The recorded metadata of the model directory `dir`, checked against its id.
fn installed(paths: &DrivePaths, dir: &Path, id: &str) -> Result<ManagedModel, InferenceError> {
    files::safe_path(dir)?;
    let model: ManagedModel = files::read_json(&dir.join("model.json"))?;
    if model.id != id
        || model.sha256 != id[2..]
        || model.path != relative(paths, &dir.join("model.gguf"))?
    {
        return Err(InferenceError::Integrity(
            "managed model metadata path/digest mismatch".into(),
        ));
    }
    Ok(model)
}
/// Stands in for a model directory without usable metadata.
fn unreadable(paths: &DrivePaths, dir: &Path, id: &str) -> Result<ManagedModel, InferenceError> {
    Ok(ManagedModel {
        id: id.to_owned(),
        name: format!("Unreadable model {}", &id[..14]),
        path: relative(paths, &dir.join("model.gguf"))?,
        sha256: id[2..].to_owned(),
        size_bytes: 0,
        gguf_version: 0,
        context_window: None,
        availability: Availability::Corrupt,
    })
}
fn availability(
    path: &Path,
    model: &ManagedModel,
    cancel: &CancelToken,
) -> Result<Availability, InferenceError> {
    if !path.exists() {
        return Ok(Availability::Missing);
    }
    match files::digest(path, cancel) {
        Ok((digest, size))
            if digest == model.sha256
                && size == model.size_bytes
                && gguf::inspect(path).is_ok() =>
        {
            Ok(Availability::Available)
        }
        Err(InferenceError::Cancelled) => Err(InferenceError::Cancelled),
        _ => Ok(Availability::Corrupt),
    }
}
pub(crate) fn import(
    paths: &DrivePaths,
    source: &Path,
    name: Option<&str>,
    cancel: &CancelToken,
) -> Result<ManagedModel, InferenceError> {
    files::check_cancel(cancel)?;
    let metadata = files::regular(source)?;
    let header = gguf::inspect(source)?;
    let name = name
        .map(str::to_owned)
        .or_else(|| source.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "Model".into());
    if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err(InferenceError::Invalid(
            "model name must be 1-128 printable bytes".into(),
        ));
    }
    let existing = list(paths)?;
    if existing.iter().any(|m| m.name.eq_ignore_ascii_case(&name)) {
        return Err(InferenceError::Conflict(
            "a model with that name is already installed".into(),
        ));
    }
    let parent = paths.models();
    files::free_space(&parent, metadata.len())?;
    let stage = files::Stage::new(&parent)?;
    let (digest, size) = files::copy(source, &stage.0.join("model.gguf"), cancel)?;
    let checksum = source.with_extension("gguf.sha256");
    if checksum.exists() {
        if files::regular(&checksum)?.len() > 4096 {
            return Err(InferenceError::Integrity(
                "checksum sidecar too large".into(),
            ));
        }
        let text = fs::read_to_string(&checksum)?;
        let expected = text.split_whitespace().next().unwrap_or("");
        if expected.len() != 64
            || !expected.bytes().all(|b| b.is_ascii_hexdigit())
            || !expected.eq_ignore_ascii_case(&digest)
        {
            return Err(InferenceError::Integrity(
                "model checksum does not match source sidecar".into(),
            ));
        }
    }
    // Validate the copied bytes as well as the source; no incomplete install is published.
    let copied = gguf::inspect(&stage.0.join("model.gguf"))?;
    if copied.version != header.version || copied.context != header.context {
        return Err(InferenceError::Integrity(
            "GGUF metadata changed during import".into(),
        ));
    }
    let id = format!("m-{digest}");
    let target = parent.join(&id);
    if target.exists() {
        return Err(InferenceError::Conflict(
            "this model digest is already installed".into(),
        ));
    }
    let model = ManagedModel {
        id,
        name,
        path: relative(paths, &target.join("model.gguf"))?,
        sha256: digest,
        size_bytes: size,
        gguf_version: copied.version,
        context_window: copied.context,
        availability: Availability::Available,
    };
    files::write_json(&stage.0.join("model.json"), &model)?;
    files::check_cancel(cancel)?;
    files::rename(&stage.0, &target)?;
    Ok(model)
}
/// Remove a model directory, whatever state its metadata and weights are in. It
/// leaves the catalog in one rename before anything is deleted, so an
/// interrupted removal never shows up as a broken model; [`sweep_removed`]
/// finishes it.
pub(crate) fn remove(paths: &DrivePaths, id: &str) -> Result<(), InferenceError> {
    validate_id(id)?;
    let parent = paths.models();
    let dir = parent.join(id);
    if fs::symlink_metadata(&dir).is_err() {
        return Err(InferenceError::NotFound("model is not installed".into()));
    }
    files::safe_path(&dir)?;
    for item in fs::read_dir(&dir)? {
        let item = item?;
        if item.file_name() != "model.gguf" && item.file_name() != "model.json" {
            return Err(InferenceError::Integrity(
                "unexpected files in managed model directory".into(),
            ));
        }
        files::regular(&item.path())?;
    }
    let removed = parent.join(format!("{REMOVED_PREFIX}{}", files::unique()?));
    files::rename(&dir, &removed)?;
    files::remove_flat(&removed)
}
/// Finish removals that an exit or unplugged drive interrupted.
pub(crate) fn sweep_removed(paths: &DrivePaths) {
    for entry in fs::read_dir(paths.models()).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .starts_with(REMOVED_PREFIX)
        {
            // A leftover that cannot be deleted yet is retried at the next open.
            let _ = files::remove_flat(&entry.path());
        }
    }
}
