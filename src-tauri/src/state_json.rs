//! Shared guarded read/write helpers for small JSON preference files under `.riggverk/`.

use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

const LEVEL_SCHEMA_VERSION: u32 = 1;
pub(crate) const LEVEL_MAX_FILE_BYTES: u64 = 4 * 1024;

/// Outcome of reading a guarded state JSON file.
pub(crate) enum Stored<T> {
    Absent,
    Usable(T),
    /// Valid JSON of another schema version: written by another version of the app.
    Foreign,
    /// Unreadable, oversized, not a regular file, behind a link, or invalid JSON/content.
    Unusable,
}

pub(crate) fn state_path(workspace_root: &Path, file: &str) -> PathBuf {
    crate::workspace_layout::state_file(workspace_root, file)
}

/// Reads raw UTF-8 text from a state file after rejecting symlinks, non-regular files, and
/// oversized files.
pub(crate) fn read_text(
    workspace_root: &Path,
    file: &str,
    label: &str,
    max_bytes: u64,
) -> Stored<String> {
    let path = state_path(workspace_root, file);
    if crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, label).is_err()
        || crate::path_safety::reject_symlink(&path, label).is_err()
    {
        return Stored::Unusable;
    }
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Stored::Absent,
        Err(_) => return Stored::Unusable,
    };
    if !meta.is_file() || meta.len() > max_bytes {
        return Stored::Unusable;
    }
    match fs::read_to_string(&path) {
        Ok(raw) => Stored::Usable(raw),
        Err(_) => Stored::Unusable,
    }
}

/// Serializes `document` as pretty JSON and checks an optional size limit.
pub(crate) fn serialize_json<T: Serialize>(
    label: &str,
    document: &T,
    size_limit: Option<(u64, &str)>,
) -> Result<Vec<u8>, String> {
    let raw = serde_json::to_vec_pretty(document)
        .map_err(|error| format!("serialize {label}: {error}"))?;
    if let Some((max_bytes, overflow_msg)) = size_limit {
        if raw.len() as u64 > max_bytes {
            return Err(overflow_msg.to_string());
        }
    }
    Ok(raw)
}

/// Serializes `document` as pretty JSON and publishes it atomically under the state folder.
pub(crate) fn write_json<T: Serialize>(
    workspace_root: &Path,
    file: &str,
    label: &str,
    document: &T,
    size_limit: Option<(u64, &str)>,
) -> Result<(), String> {
    let raw = serialize_json(label, document, size_limit)?;
    crate::managed_state::ensure_data_folder(workspace_root)?;
    crate::safe_filesystem::write_regular_file_atomic(
        &state_path(workspace_root, file),
        &raw,
        workspace_root,
    )
    .map_err(|error| format!("write {label}: {error}"))
}

#[derive(Debug, Serialize, Deserialize)]
struct LevelDocument {
    schema_version: u32,
    level: serde_json::Value,
}

pub(crate) struct LevelStoreSpec {
    pub file: &'static str,
    pub label: &'static str,
    pub unusable: &'static str,
    pub foreign: &'static str,
}

fn read_level_stored<T: DeserializeOwned>(
    workspace_root: &Path,
    spec: &LevelStoreSpec,
) -> Stored<T> {
    let raw = match read_text(workspace_root, spec.file, spec.label, LEVEL_MAX_FILE_BYTES) {
        Stored::Usable(raw) => raw,
        Stored::Absent => return Stored::Absent,
        Stored::Foreign => return Stored::Foreign,
        Stored::Unusable => return Stored::Unusable,
    };
    let Ok(document) = serde_json::from_str::<LevelDocument>(&raw) else {
        return Stored::Unusable;
    };
    if document.schema_version != LEVEL_SCHEMA_VERSION {
        return Stored::Foreign;
    }
    match serde_json::from_value::<T>(document.level) {
        Ok(level) => Stored::Usable(level),
        Err(_) => Stored::Unusable,
    }
}

/// Loads a single-level preference file; absent returns `T::default()`.
pub(crate) fn load_level<T: Default + DeserializeOwned>(
    workspace_root: &Path,
    spec: &LevelStoreSpec,
) -> Result<T, String> {
    match read_level_stored(workspace_root, spec) {
        Stored::Absent => Ok(T::default()),
        Stored::Usable(level) => Ok(level),
        Stored::Foreign => Err(spec.foreign.to_string()),
        Stored::Unusable => Err(spec.unusable.to_string()),
    }
}

/// Prepares serialized bytes for a single-level preference file when the value changed; returns
/// `Ok(None)` when unchanged, and refuses to overwrite an unusable or foreign file.
pub(crate) fn prepare_level_write<T: Copy + Eq + Default + Serialize + DeserializeOwned>(
    workspace_root: &Path,
    spec: &LevelStoreSpec,
    level: T,
) -> Result<Option<Vec<u8>>, String> {
    if load_level::<T>(workspace_root, spec)? == level {
        return Ok(None);
    }
    let document = LevelDocument {
        schema_version: LEVEL_SCHEMA_VERSION,
        level: serde_json::to_value(level)
            .map_err(|error| format!("serialize {}: {error}", spec.label))?,
    };
    serialize_json(spec.label, &document, None).map(Some)
}
