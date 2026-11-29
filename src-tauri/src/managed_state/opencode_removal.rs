//! Taking the app's values out of `opencode.json` and `tui.json`, or putting the user's earlier
//! values back: the backup that holds an earlier value, what becomes of each path the record lists,
//! and the bytes to write. Wired into the planner, the apply and the undo from slice 6a-2 on.

use std::fs;
use std::path::Path;

use super::is_plain_relative;
use crate::artifact_registry::ArtifactId;

/// The most a transaction manifest is read with, far above what its operations can hold.
const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

/// The file of `artifact` as transaction `transaction` backed it up before it wrote, parsed as a
/// strict JSON object, to be used in memory only: what an earlier value of a `replaced` entry is
/// read from. `None` whenever it cannot be proven to be that backup: a malformed id, a transaction
/// folder that is gone, linked or someone else could have written, a manifest of another workspace,
/// no operation for `artifact`, no backup (the write created the file), a backup path that is not
/// plain, a linked backup, or one the strict reader refuses (not JSON, not an object, too large).
/// The manifest's schema version is not checked: only the workspace and the operation are read, so
/// a backup a later version made still resolves. Creates nothing, and no text of the manifest or
/// the backup leaves this function. `_home` is not needed: the backup root follows the process
/// environment, as for every transaction.
#[allow(dead_code)] // Called by the planner, the apply and the undo from slice 6a-2 on.
pub(crate) fn transaction_backup_object(
    workspace_root: &Path,
    _home: &Path,
    artifact: &ArtifactId,
    transaction: &str,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    use crate::setup_transaction as transactions;
    if !crate::commands::setup::validate_transaction_id_format(transaction) {
        return None;
    }
    let root = crate::commands::backups::backup_root().ok()?;
    let folder = root.join("setup").join(transaction);
    if !fs::symlink_metadata(&folder).ok()?.is_dir() {
        return None;
    }
    transactions::reject_symlink_parent_chain(&folder, &root, "transaction root").ok()?;
    transactions::check_transaction_folder_trusted(&folder).ok()?;
    let manifest = folder.join("manifest.json");
    if fs::symlink_metadata(&manifest).ok()?.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    let raw = fs::read_to_string(&manifest).ok()?;
    let recorded = transactions::read_manifest_header(&raw)
        .ok()?
        .workspace_key?;
    let current = transactions::workspace_key(workspace_root).ok()?;
    if !transactions::workspace_keys_match(&recorded, &current) {
        return None;
    }
    // Read loosely: an operation of an artifact this version does not know must not hide this one.
    let wanted = serde_json::to_value(artifact).ok()?;
    let manifest: serde_json::Value = serde_json::from_str(&raw).ok()?;
    let rel = manifest
        .get("operations")?
        .as_array()?
        .iter()
        .find(|operation| operation.get("artifact") == Some(&wanted))?
        .get("backup_rel")?
        .as_str()?;
    if !is_plain_relative(rel) {
        return None;
    }
    let backup = folder.join(rel);
    transactions::check_backup_trusted(&backup, &folder).ok()?;
    crate::light_mcp::read_object(&backup).ok()?
}
