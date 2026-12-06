//! Compact managed artifact state for setup reconciliation.
//!
//! Records only app-owned artifacts that Riggverk has successfully applied.
//! Unknown files are never added merely because they live inside a managed parent.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::artifact_registry::{expand_surface, ArtifactId};
use crate::platform_paths::{names_match, Platform};
use crate::setup_fingerprint;
use crate::setup_lifecycle::SetupSurfaceId;
use crate::skill_roots::SkillScope;
use crate::skill_sources::{BundleOnly, SourceRoot};

pub const MANAGED_STATE_SCHEMA_VERSION: u32 = 2;
pub const MANAGED_STATE_REL: &str = ".riggverk/managed-state.json";
/// Where builds before the rename kept the ownership records. Read in place until the first write
/// moves the state folder (see `workspace_layout`).
pub(crate) const LEGACY_MANAGED_STATE_REL: &str = ".agent-workspace/managed-state.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagedArtifactRecord {
    /// Stable logical identity (serialized ArtifactId or workspace rel path key).
    pub identity: String,
    /// Managed content digest after last successful apply.
    pub hash: String,
    /// Setup surface when the artifact is harness-owned.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface: Option<String>,
    /// OpenCode config only: the `agent.<role>.model` values the app wrote at the last apply that
    /// left the file current, by role. Proof that a pin is the app's: a value not recorded here
    /// and not pinned by the model override is the user's, never changed or removed. Records
    /// from older versions have none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub role_models: BTreeMap<String, String>,
    /// Claude's `settings.json` and the MCP files with a Playwright entry only: the leaves the app
    /// wrote, by JSON path (`attribution.commit`, `skillOverrides.retro`, `mcpServers.playwright`),
    /// each with the digest of the value written, never the value. A leaf is the app's only while
    /// its value still has that digest; `attribution`, `skillOverrides` and the servers key
    /// themselves are listed when the app created the object. A `settings.json` record without an
    /// attribution entry (`None` included: a record of an older version) owns the attribution
    /// leaves while its `hash` says so (see [`claude_settings_owned`]); an MCP record without the
    /// field owns the entry while the installed one has its `hash` (see [`mcp_entry_owned`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owned_values: Option<BTreeMap<String, String>>,
    /// `opencode.json` and `tui.json` only: the owned paths whose value went over one the app had
    /// not written, each with the digest of that earlier value and the transaction whose backup
    /// holds the file as it was before. Never the value. An entry stays while the path is owned
    /// or absent from the file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub replaced: BTreeMap<String, ReplacedValue>,
    /// `opencode.json` and `tui.json` only: owned paths that a record of an older version (one
    /// without `owned_values`) held with another value at the first write of this version. Whose
    /// that value was is not known, so the earlier value is never recorded as the user's.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub origin_unknown: BTreeSet<String>,
    /// `opencode.json` and `tui.json` only: the last write of the file was the removal of the
    /// app's values (its target off). The next write with the target on is then planned as for a
    /// file without a record: the user may have changed anything meanwhile, and the write goes
    /// over it, pointing to what it replaces.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub after_removal: bool,
}

/// Where the value a path held before the app wrote over it can be found.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReplacedValue {
    /// The digest of the earlier value, as `owned_values` digests a value.
    pub digest: String,
    /// The transaction whose backup holds the file with the earlier value.
    pub transaction: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ManagedState {
    pub schema_version: u32,
    /// Fingerprint of the canonical bundled inventory at last successful update.
    pub bundled_version: String,
    pub artifacts: Vec<ManagedArtifactRecord>,
}

static STATE_TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn managed_state_path(workspace_root: &Path) -> PathBuf {
    crate::workspace_layout::state_file(workspace_root, "managed-state.json")
}

/// Creates the data folder, owner-only, for the first write that needs it (a state file, a
/// personal doc or an install). A fresh profile has none, and nothing creates it at launch.
pub fn ensure_data_folder(workspace_root: &Path) -> Result<(), String> {
    crate::safe_filesystem::create_private_leaf_directory(workspace_root)
        .map_err(|e| format!("create workspace folder: {e}"))
}

pub fn artifact_identity(artifact: &ArtifactId) -> String {
    match artifact {
        ArtifactId::WorkspaceFile(rel) => workspace_file_identity(rel.as_str()),
        _ => serde_json::to_string(artifact).unwrap_or_else(|_| format!("{artifact:?}")),
    }
}

pub fn workspace_file_identity(rel_path: &str) -> String {
    format!("workspace:file:{rel_path}")
}

pub fn read_managed_state(workspace_root: &Path) -> Option<ManagedState> {
    let path = managed_state_path(workspace_root);
    crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, "managed-state").ok()?;
    if !path.is_file() {
        return None;
    }
    let raw = fs::read_to_string(&path).ok()?;
    let state: ManagedState = serde_json::from_str(&raw).ok()?;
    if state.schema_version != MANAGED_STATE_SCHEMA_VERSION {
        return None;
    }
    if state
        .artifacts
        .iter()
        .any(|artifact| !crate::stable_digest::valid(&artifact.hash))
        || !crate::stable_digest::valid(&state.bundled_version)
    {
        return None;
    }
    Some(normalize_identities(state))
}

/// Identity under which a record is looked up today. Older versions recorded the `SKILL.md` of a
/// skill under a per-harness identity; the same file is now a `SkillFile`. Without this, such a
/// record would look stale next to the wanted `SkillFile` at the same destination, and the plan
/// would both update and remove one file.
fn current_identity(identity: &str) -> String {
    crate::managed_bootstrap::artifact_from_identity(identity)
        .ok()
        .and_then(|artifact| artifact.current_equivalent())
        .map_or_else(
            || identity.to_string(),
            |current| artifact_identity(&current),
        )
}

/// Records under legacy identities move to their current identity. When both identities of one
/// file are present the first record wins.
fn normalize_identities(mut state: ManagedState) -> ManagedState {
    let mut seen = HashSet::new();
    state.artifacts = state
        .artifacts
        .into_iter()
        .map(|mut record| {
            record.identity = current_identity(&record.identity);
            record
        })
        .filter(|record| seen.insert(record.identity.clone()))
        .collect();
    state
}

/// Atomic write with backup of the previous state file when present.
/// Drops the records of skill files in a folder an import was read from (see
/// [`crate::setup_transaction::ImportOrigins`]): the file there is the user's original, so a record
/// of it (an earlier version adopted copies equal to the source) grants nothing and would only make
/// the original read as installed by the app. Released origins keep theirs: a plan ignores those
/// already. Best effort: a state that cannot be read or written is left as it is.
pub(crate) fn drop_import_origin_records(
    workspace_root: &Path,
    home: &Path,
    sources: &crate::skill_sources::SkillSources,
) {
    let origins = crate::setup_transaction::ImportOrigins::of(sources, home);
    let Some(mut state) = read_managed_state(workspace_root) else {
        return;
    };
    let before = state.artifacts.len();
    state.artifacts.retain(|record| {
        crate::managed_bootstrap::artifact_from_identity(&record.identity)
            .map(|artifact| !origins.covers(&artifact, home))
            .unwrap_or(true)
    });
    if state.artifacts.len() != before {
        if let Err(error) = write_managed_state_atomic(workspace_root, &state) {
            eprintln!("riggverk: kept the records of imported originals: {error}");
        }
    }
}

pub fn write_managed_state_atomic(
    workspace_root: &Path,
    state: &ManagedState,
) -> Result<(), String> {
    validate_state(state)?;
    let json =
        serde_json::to_vec_pretty(state).map_err(|e| format!("serialize managed-state: {e}"))?;
    write_managed_state_raw_atomic(workspace_root, &json)
}

pub fn write_managed_state_raw_atomic(workspace_root: &Path, raw: &[u8]) -> Result<(), String> {
    let state: ManagedState =
        serde_json::from_slice(raw).map_err(|e| format!("parse managed-state: {e}"))?;
    validate_state(&state)?;
    write_raw_atomic(workspace_root, raw)
}

pub fn restore_managed_state_raw_atomic(workspace_root: &Path, raw: &[u8]) -> Result<(), String> {
    let _: serde_json::Value =
        serde_json::from_slice(raw).map_err(|e| format!("parse previous managed-state: {e}"))?;
    write_raw_atomic(workspace_root, raw)
}

fn write_raw_atomic(workspace_root: &Path, raw: &[u8]) -> Result<(), String> {
    let path = managed_state_path(workspace_root);
    crate::path_safety::reject_path_escape(&path, workspace_root, "managed-state")?;
    crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, "managed-state")?;
    ensure_data_folder(workspace_root)?;
    if let Some(parent) = path.parent() {
        crate::safe_filesystem::create_private_directory_all_no_symlinks(parent, workspace_root)
            .map_err(|e| format!("create managed-state parent: {e}"))?;
    }
    crate::path_safety::reject_symlink(&path, "managed-state")?;
    crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, "managed-state")?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let sequence = STATE_TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_extension(format!(
        "json.{}.{}.{}.tmp",
        std::process::id(),
        nonce,
        sequence
    ));
    crate::path_safety::reject_path_escape(&temp, workspace_root, "managed-state temporary file")?;
    crate::path_safety::reject_symlink_parent_chain(
        &temp,
        workspace_root,
        "managed-state temporary file",
    )?;
    crate::path_safety::reject_symlink(&temp, "managed-state temporary file")?;
    let mut output = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|e| format!("create managed-state temp: {e}"))?;
    output
        .write_all(raw)
        .map_err(|e| format!("write managed-state temp: {e}"))?;
    output
        .sync_all()
        .map_err(|e| format!("flush managed-state temp: {e}"))?;
    drop(output);
    fs::rename(&temp, &path).map_err(|e| format!("replace managed-state: {e}"))?;
    if let Some(parent) = path.parent() {
        flush_parent_directory(parent)?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn flush_parent_directory(parent: &Path) -> Result<(), String> {
    fs::File::open(parent)
        .and_then(|directory| directory.sync_all())
        .map_err(|e| format!("flush managed-state parent: {e}"))
}

#[cfg(windows)]
fn flush_parent_directory(_parent: &Path) -> Result<(), String> {
    Ok(())
}

fn validate_state(state: &ManagedState) -> Result<(), String> {
    if state.schema_version != MANAGED_STATE_SCHEMA_VERSION {
        return Err(format!(
            "unsupported managed-state schema {}",
            state.schema_version
        ));
    }
    if !crate::stable_digest::valid(&state.bundled_version) {
        return Err("invalid bundled managed-state digest".to_string());
    }
    let mut identities = HashSet::new();
    for artifact in &state.artifacts {
        if artifact.identity.is_empty()
            || !identities.insert(artifact.identity.as_str())
            || !crate::stable_digest::valid(&artifact.hash)
        {
            return Err("invalid managed-state artifact record".to_string());
        }
    }
    Ok(())
}

/// Drops the records of `artifact`'s skill file under another case (`Notes.md` for `notes.md`):
/// on a case-insensitive volume they are the one file the new record now covers. Linux compares
/// exactly, so nothing is dropped there.
fn drop_case_variants(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    artifact: &crate::artifact_registry::ArtifactId,
) {
    let Some(file) = artifact.as_skill_file() else {
        return;
    };
    let own = artifact_identity(artifact);
    records.retain(|identity, _| {
        // The identity string differs in case too; checked first, so a plan parses no record of
        // another file.
        *identity == own
            || !names_match(identity, &own, Platform::current())
            || crate::managed_bootstrap::artifact_from_identity(identity)
                .ok()
                .and_then(|other| other.as_skill_file())
                .is_none_or(|other| !file.same_file(&other))
    });
}

/// The transaction whose apply a new state follows: its id and the folder of its backups.
#[derive(Debug, Clone, Copy)]
pub struct Transaction<'a> {
    pub id: &'a str,
    pub backup_dir: &'a Path,
}

/// The state after an apply. `transaction` is the apply's; without it a write of `opencode.json`
/// or `tui.json` records no paths (see [`record_opencode_values`]).
pub fn next_state_from_operations<R: SourceRoot + ?Sized>(
    previous: Option<&ManagedState>,
    bundled_root: &R,
    runtime_root: &Path,
    home: &Path,
    transaction: Option<Transaction<'_>>,
    operations: &[crate::setup_transaction::ArtifactManifestOperation],
    selected: &[crate::setup_transaction::PlannedArtifact],
) -> Result<ManagedState, String> {
    let mut records: HashMap<String, ManagedArtifactRecord> = previous
        .into_iter()
        .flat_map(|state| state.artifacts.iter().cloned())
        .map(|record| (record.identity.clone(), record))
        .collect();
    for operation in operations {
        let identity = artifact_identity(&operation.artifact);
        match operation.kind {
            crate::setup_lifecycle::OperationKind::Create
            | crate::setup_lifecycle::OperationKind::Update => {
                let hash = operation
                    .post_apply_digest
                    .clone()
                    .ok_or_else(|| format!("missing validated digest for {identity}"))?;
                drop_case_variants(&mut records, &operation.artifact);
                records.insert(
                    identity.clone(),
                    ManagedArtifactRecord {
                        identity,
                        hash,
                        surface: serde_json::to_value(operation.surface)
                            .ok()
                            .and_then(|value| value.as_str().map(str::to_string)),
                        role_models: Default::default(),
                        replaced: Default::default(),
                        origin_unknown: Default::default(),
                        after_removal: false,
                        owned_values: None,
                    },
                );
            }
            crate::setup_lifecycle::OperationKind::Remove => {
                records.remove(&identity);
            }
            _ => {}
        }
    }
    // Nothing is adopted while the OpenCode target is off: a `NoChange` then says only that nothing
    // is taken out of the file, not that it is what the app writes.
    for planned in selected.iter().filter(|planned| {
        planned.kind == crate::setup_lifecycle::OperationKind::NoChange
            && !crate::setup_transaction::opencode_planned_while_off(&planned.artifact)
    }) {
        let identity = artifact_identity(&planned.artifact);
        if records.contains_key(&identity) {
            continue;
        }
        let expected = setup_fingerprint::artifact_effective_source_digest(
            &planned.artifact,
            bundled_root,
            runtime_root,
            home,
        )?;
        let installed = setup_fingerprint::artifact_installed_managed_digest(
            &planned.artifact,
            runtime_root,
            home,
        )?;
        if expected != installed || installed == setup_fingerprint::ABSENT_DIGEST {
            return Err(format!("cannot adopt unverified exact artifact {identity}"));
        }
        drop_case_variants(&mut records, &planned.artifact);
        records.insert(
            identity.clone(),
            ManagedArtifactRecord {
                identity,
                hash: installed,
                surface: serde_json::to_value(planned.surface)
                    .ok()
                    .and_then(|value| value.as_str().map(str::to_string)),
                role_models: Default::default(),
                replaced: Default::default(),
                origin_unknown: Default::default(),
                after_removal: false,
                owned_values: None,
            },
        );
    }
    record_claude_settings_values(&mut records, previous, operations, selected);
    end_claude_settings_ownership_of_changed_leaves(&mut records, runtime_root, home);
    sync_claude_settings_hash(&mut records);
    record_mcp_entry_values(
        &mut records,
        previous,
        operations,
        selected,
        runtime_root,
        home,
    );
    record_opencode_values(
        &mut records,
        bundled_root,
        previous,
        operations,
        runtime_root,
        home,
        transaction,
    );
    refresh_records_matching_source(&mut records, bundled_root, runtime_root, home);
    record_opencode_role_models(&mut records, bundled_root, runtime_root, home);
    let mut artifacts: Vec<_> = records.into_values().collect();
    artifacts.sort_by(|a, b| a.identity.cmp(&b.identity));
    Ok(ManagedState {
        schema_version: MANAGED_STATE_SCHEMA_VERSION,
        bundled_version: compute_bundled_version(
            bundled_root.bundle(),
            home,
            bundled_root.bundle(),
        )?,
        artifacts,
    })
}

/// Refresh records whose installed artifact already equals the current
/// bundled source. That equality proves the app owns the content even when the
/// file was synced by other means, so the record must follow it; a stale hash
/// would turn the next source change into a false conflict. Artifacts that
/// differ from both the record and the source are user-modified and keep their
/// record untouched.
fn refresh_records_matching_source<R: SourceRoot + ?Sized>(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    bundled_root: &R,
    runtime_root: &Path,
    home: &Path,
) {
    for record in records.values_mut() {
        let Ok(artifact) = crate::managed_bootstrap::artifact_from_identity(&record.identity)
        else {
            continue;
        };
        // Attribution values equal to the app's are the user's own unless the app wrote them:
        // only an apply that writes them makes them the app's (see `record_claude_settings_values`).
        // The same holds for the Playwright entry of an MCP file: its `hash` follows the record's
        // ownership (see `record_mcp_entry_values`).
        if artifact == ArtifactId::ClaudeSettings
            || crate::setup_transaction::mcp_entry_paths(&artifact).is_some()
        {
            continue;
        }
        let Ok(installed) =
            setup_fingerprint::artifact_installed_managed_digest(&artifact, runtime_root, home)
        else {
            continue;
        };
        if installed == setup_fingerprint::ABSENT_DIGEST || installed == record.hash {
            continue;
        }
        let matches_source = setup_fingerprint::artifact_effective_source_digest(
            &artifact,
            bundled_root,
            runtime_root,
            home,
        )
        .is_ok_and(|source| source == installed);
        if matches_source {
            record.hash = installed;
        }
    }
}

/// What the record of `settings.json` owns: its `owned_values`, and for a record without an
/// attribution entry, both attribution leaves while its `hash` is the digest of the two values
/// (versions before `owned_values` kept nothing else for them).
pub fn claude_settings_owned(record: &ManagedArtifactRecord) -> crate::claude_settings::Owned {
    let legacy_owner = setup_fingerprint::claude_settings_attribution_digest()
        .is_ok_and(|digest| digest == record.hash);
    crate::claude_settings::owned_with_legacy(record.owned_values.as_ref(), legacy_owner)
}

/// The record of `settings.json` after any apply. The leaves it owns are the previous record's
/// (an older record's by its hash, carried forward into `owned_values`) with the additions and
/// removals of an apply that wrote the file (see
/// [`end_claude_settings_ownership_of_changed_leaves`] for the ones the user changed). A user's
/// own value is never adopted: only a write adds a leaf. A record that never owned a leaf keeps
/// `None`.
fn record_claude_settings_values(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    previous: Option<&ManagedState>,
    operations: &[crate::setup_transaction::ArtifactManifestOperation],
    selected: &[crate::setup_transaction::PlannedArtifact],
) {
    use crate::setup_lifecycle::OperationKind;
    let artifact = ArtifactId::ClaudeSettings;
    let wrote = operations.iter().any(|operation| {
        operation.artifact == artifact
            && matches!(
                operation.kind,
                OperationKind::Create | OperationKind::Update
            )
    });
    let identity = artifact_identity(&artifact);
    let Some(record) = records.get_mut(&identity) else {
        return;
    };
    let before = previous
        .into_iter()
        .flat_map(|state| state.artifacts.iter())
        .find(|record| record.identity == identity);
    let owned_before = before.map(claude_settings_owned);
    let leaves = selected
        .iter()
        .find(|planned| planned.artifact == artifact)
        .and_then(|planned| planned.settings.as_ref())
        .filter(|_| wrote);
    let owned = match leaves {
        Some(leaves) => crate::claude_settings::owned_after(owned_before.as_ref(), leaves),
        None => owned_before.unwrap_or_default(),
    };
    let had = before.is_some_and(|before| before.owned_values.is_some());
    record.owned_values = (had || !owned.is_empty()).then_some(owned);
}

/// At every apply, whatever it wrote: an owned leaf of `settings.json` that no longer holds the
/// value the app wrote is the user's from then on, and stays theirs if they later write the
/// app's value back by hand. A file the app cannot read keeps the record as it is.
fn end_claude_settings_ownership_of_changed_leaves(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    runtime_root: &Path,
    home: &Path,
) {
    let artifact = ArtifactId::ClaudeSettings;
    let Some(owned) = records
        .get_mut(&artifact_identity(&artifact))
        .and_then(|record| record.owned_values.as_mut())
        .filter(|owned| !owned.is_empty())
    else {
        return;
    };
    let Ok(installed) = artifact
        .resolve_dest(home, runtime_root)
        .map_err(|_| ())
        .and_then(|dest| crate::claude_settings::read(&dest).map_err(|_| ()))
    else {
        return;
    };
    *owned = crate::claude_settings::still_owned(&installed.unwrap_or_default(), owned);
}

/// The `hash` of the record of `settings.json` follows `owned_values`: the digest of the two
/// attribution values while it owns both, [`setup_fingerprint::ABSENT_DIGEST`] otherwise. Versions
/// that know no `owned_values` decide from it alone, and so does [`claude_settings_owned`] for a
/// record without an attribution entry: ownership that ended never comes back from the hash.
fn sync_claude_settings_hash(records: &mut HashMap<String, ManagedArtifactRecord>) {
    let Some(record) = records.get_mut(&artifact_identity(&ArtifactId::ClaudeSettings)) else {
        return;
    };
    let owned = record.owned_values.clone().unwrap_or_default();
    record.hash = match setup_fingerprint::claude_settings_attribution_digest() {
        Ok(digest) if crate::claude_settings::owns_attribution(&owned) => digest,
        _ => setup_fingerprint::ABSENT_DIGEST.to_string(),
    };
}

/// The digest an owned servers key is recorded with: that of an empty object, as for the objects
/// of `settings.json`.
fn created_object_digest() -> String {
    crate::stable_digest::bytes(b"{}")
}

/// What the record of an MCP file with a Playwright entry owns: its `owned_values`, and for a record
/// without them (one of an older version) the entry while `installed` (the digest of the entry the
/// file holds now) is the record's `hash`. Such a record never owns the servers key.
pub fn mcp_entry_owned(
    record: &ManagedArtifactRecord,
    installed: Option<&str>,
) -> crate::claude_settings::Owned {
    if let Some(owned) = &record.owned_values {
        return owned.clone();
    }
    crate::managed_bootstrap::artifact_from_identity(&record.identity)
        .ok()
        .and_then(|artifact| crate::setup_transaction::mcp_entry_paths(&artifact))
        .filter(|_| {
            record.hash != setup_fingerprint::ABSENT_DIGEST
                && installed == Some(record.hash.as_str())
        })
        .map(|(_, entry)| [(entry, record.hash.clone())].into())
        .unwrap_or_default()
}

/// The records of the MCP files with a Playwright entry after any apply. Every one this version
/// writes carries `owned_values`, so the rule for older records applies to one record at most
/// once: an older record's ownership is carried forward (judged on the file as it is, while no
/// operation touched it), a write adds the entry with the digest it wrote and the servers key when
/// it created it, a removal takes away what it removed, and a record that only proves the entry
/// was already there (`NoChange`) owns nothing: a user's own entry is never adopted. An owned
/// entry the user changed is theirs from then on, whatever they write later. The `hash` follows:
/// the owned entry's digest, [`setup_fingerprint::ABSENT_DIGEST`] while nothing is owned, so a
/// version that knows no `owned_values` treats a differing entry as the user's too. A file that
/// cannot be read keeps the record as it is.
fn record_mcp_entry_values(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    previous: Option<&ManagedState>,
    operations: &[crate::setup_transaction::ArtifactManifestOperation],
    selected: &[crate::setup_transaction::PlannedArtifact],
    runtime_root: &Path,
    home: &Path,
) {
    use crate::setup_lifecycle::OperationKind;
    for (identity, record) in records.iter_mut() {
        let Ok(artifact) = crate::managed_bootstrap::artifact_from_identity(identity) else {
            continue;
        };
        let Some((root, entry)) = crate::setup_transaction::mcp_entry_paths(&artifact) else {
            continue;
        };
        let before = previous
            .into_iter()
            .flat_map(|state| state.artifacts.iter())
            .find(|record| record.identity == *identity);
        let operation = operations.iter().find(|operation| {
            operation.artifact == artifact
                && matches!(
                    operation.kind,
                    OperationKind::Create | OperationKind::Update
                )
        });
        // A file is opened only when there is something to decide from it.
        let presence = (operation.is_some()
            || before.is_some_and(|before| {
                before
                    .owned_values
                    .as_ref()
                    .is_none_or(|owned| !owned.is_empty())
            }))
        .then(|| crate::setup_transaction::mcp_entry_presence(&artifact, runtime_root, home))
        .flatten();
        let planned = selected.iter().find(|planned| planned.artifact == artifact);
        let leaves = planned
            .and_then(|planned| planned.settings.clone())
            .unwrap_or_default();
        let removal = planned.is_some_and(|planned| planned.rules_rewrite.is_some());
        let mut owned = match (before, operation) {
            (Some(before), _) if before.owned_values.is_some() => {
                before.owned_values.clone().unwrap_or_default()
            }
            // A removal is planned only for an entry the record owned.
            (Some(before), Some(_)) if removal => mcp_entry_owned(before, Some(&before.hash)),
            (Some(before), None) => match &presence {
                Some((_, digest)) => mcp_entry_owned(before, Some(digest)),
                None => continue,
            },
            _ => Default::default(),
        };
        match operation {
            Some(_) if removal => {
                for path in &leaves.removed {
                    owned.remove(path);
                }
                if leaves.dropped_object {
                    owned.remove(&root);
                }
            }
            Some(operation) => {
                if let Some(digest) = &operation.post_apply_digest {
                    owned.insert(entry.clone(), digest.clone());
                }
                if leaves.created_object {
                    owned.insert(root.clone(), created_object_digest());
                }
            }
            None => {}
        }
        if let Some((servers, digest)) = &presence {
            // A servers table the user gave a header line of its own is theirs from then on.
            let users_servers = owned.contains_key(&root)
                && crate::setup_transaction::mcp_servers_have_header(&artifact, runtime_root, home);
            owned.retain(|path, owned_digest| {
                if *path == entry {
                    digest == owned_digest
                } else {
                    *servers && !users_servers
                }
            });
        }
        record.hash = owned
            .get(&entry)
            .cloned()
            .unwrap_or_else(|| setup_fingerprint::ABSENT_DIGEST.to_string());
        record.owned_values = Some(owned);
    }
}

/// What a record of `settings.json`, of an MCP file with a Playwright entry, or of `opencode.json`
/// or `tui.json` owns as far as the record alone tells: an MCP record without `owned_values` (an
/// older version's) may own its entry by its `hash`; an OpenCode record without them owns nothing.
/// `None` for every other record.
fn owned_by_record(record: &ManagedArtifactRecord) -> Option<crate::claude_settings::Owned> {
    let artifact = crate::managed_bootstrap::artifact_from_identity(&record.identity).ok()?;
    if artifact == ArtifactId::ClaudeSettings {
        return Some(claude_settings_owned(record));
    }
    if is_opencode_file(&artifact) {
        return Some(record.owned_values.clone().unwrap_or_default());
    }
    crate::setup_transaction::mcp_entry_paths(&artifact)?;
    Some(mcp_entry_owned(record, Some(&record.hash)))
}

/// The previous state `raw` an undo puts back, without the ownership of `settings.json` leaves and
/// of Playwright entries that the state it replaces (`current`) no longer has: a leaf the user
/// changed after the app wrote it stays theirs through the undo of a later apply, even one that
/// wrote nothing there. What the undo wrote back (`put_back`, by record identity: leaves and
/// objects the undone write had removed, absent when the undo ran) keeps the ownership `raw` gives
/// it. A record whose ownership changes is given it explicitly, so the rule for older records can
/// never bring it back. The records of `opencode.json` and `tui.json` keep their `hash` and lose
/// the earlier values and origin marks of the paths they no longer own (see [`kept_by_undo`]).
/// `None` when nothing changes (and for a state that cannot be read): the
/// bytes go back as they are. A retried undo reads the same snapshot and finds its own result as
/// `current`, so it writes the same bytes.
pub fn keep_ended_ownership(
    raw: &[u8],
    current: Option<&ManagedState>,
    put_back: &BTreeMap<String, Vec<String>>,
) -> Option<Vec<u8>> {
    let current = current?;
    let mut state: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let mut changed = false;
    for entry in state.get_mut("artifacts")?.as_array_mut()? {
        let Ok(record) = serde_json::from_value::<ManagedArtifactRecord>(entry.clone()) else {
            continue;
        };
        let Some(before) = owned_by_record(&record) else {
            continue;
        };
        let now_record = current
            .artifacts
            .iter()
            .find(|now| now.identity == record.identity);
        let now = now_record.and_then(owned_by_record).unwrap_or_default();
        let put_back = put_back
            .get(&record.identity)
            .map(Vec::as_slice)
            .unwrap_or_default();
        if let Some(kept) = kept_by_undo(&record, now_record, put_back) {
            // The `hash` stays: it is the projection of the file, whatever the record owns.
            put_earlier_values(entry, &kept)?;
            changed = true;
            continue;
        }
        if is_opencode_record(&record) {
            continue;
        }
        let kept: crate::claude_settings::Owned = before
            .iter()
            .filter(|(path, _)| now.contains_key(*path) || put_back.contains(path))
            .map(|(path, digest)| (path.clone(), digest.clone()))
            .collect();
        if kept == before {
            continue;
        }
        let hash = if record.identity == artifact_identity(&ArtifactId::ClaudeSettings) {
            match setup_fingerprint::claude_settings_attribution_digest() {
                Ok(digest) if crate::claude_settings::owns_attribution(&kept) => digest,
                _ => setup_fingerprint::ABSENT_DIGEST.to_string(),
            }
        } else {
            kept.iter()
                .find(|(path, _)| path.contains('.'))
                .map(|(_, digest)| digest.clone())
                .unwrap_or_else(|| setup_fingerprint::ABSENT_DIGEST.to_string())
        };
        let object = entry.as_object_mut()?;
        object.insert("owned_values".into(), serde_json::to_value(&kept).ok()?);
        object.insert("hash".into(), serde_json::Value::String(hash));
        changed = true;
    }
    if !changed {
        return None;
    }
    serde_json::to_vec_pretty(&state).ok()
}

/// Writes the per-path fields of `values` into the record `entry` of a state as JSON, leaving
/// its `hash` and every other field as they are.
fn put_earlier_values(entry: &mut serde_json::Value, values: &EarlierValues) -> Option<()> {
    let object = entry.as_object_mut()?;
    object.insert(
        "owned_values".into(),
        serde_json::to_value(&values.owned).ok()?,
    );
    for (key, value) in [
        ("replaced", serde_json::to_value(&values.replaced).ok()?),
        (
            "origin_unknown",
            serde_json::to_value(&values.origin_unknown).ok()?,
        ),
    ] {
        if value.as_object().is_some_and(|map| map.is_empty())
            || value.as_array().is_some_and(|list| list.is_empty())
        {
            object.remove(key);
        } else {
            object.insert(key.into(), value);
        }
    }
    Some(())
}

/// Whether a rollback leaves the record of `artifact` without per-path fields for its operation
/// of `kind` that ended with `apply` and `rollback`: a `Create` or `Update` of `opencode.json` or
/// `tui.json` that may have written the file and that the rollback did not restore. What such a
/// record knows per path is not known to describe the file (the state may predate the write, the
/// restore may have half run), so it knows nothing: the next write takes the route of a record of
/// an older version.
///
/// | apply status \ rollback status | `Pending` | `InFlight` | `Restored` | `Failed` |
/// |--------------------------------|-----------|------------|------------|----------|
/// | `Pending` (never started)      | keep      | keep       | keep       | keep     |
/// | `InFlight`                     | strip     | strip      | keep       | strip    |
/// | `Applied`                      | strip     | strip      | keep       | strip    |
/// | `Failed`                       | strip     | strip      | keep       | strip    |
///
/// "keep" is the rule of every other undo (see [`keep_ended_ownership`]); every other kind and
/// every other artifact keep too. This is one of the two triggers of the strip; the other is a
/// current record that has no per-path fields to keep (see [`unknown_to_current`]).
pub fn strips_after_rollback(
    artifact: &ArtifactId,
    kind: crate::setup_lifecycle::OperationKind,
    apply: crate::setup_transaction::ApplyStatus,
    rollback: crate::setup_transaction::RollbackStatus,
) -> bool {
    use crate::setup_lifecycle::OperationKind;
    use crate::setup_transaction::{ApplyStatus, RollbackStatus};
    is_opencode_file(artifact)
        && matches!(kind, OperationKind::Create | OperationKind::Update)
        && apply != ApplyStatus::Pending
        && rollback != RollbackStatus::Restored
}

/// The records of `opencode.json` and `tui.json` an undo or rollback must also strip (see
/// [`strip_opencode_values`]), by identity: those the state it replaces (`current`) has no
/// per-path fields for, because it has no record of the artifact or one in the older form. What
/// the current record does not know, no undo can give back from the snapshot: the ownership it
/// would keep could be the app's or the user's. An unreadable current state decides nothing
/// here (the snapshot goes back as [`keep_ended_ownership`] leaves it).
pub fn unknown_to_current(current: Option<&ManagedState>) -> BTreeSet<String> {
    let Some(current) = current else {
        return BTreeSet::new();
    };
    [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui]
        .iter()
        .map(artifact_identity)
        .filter(|identity| {
            current
                .artifacts
                .iter()
                .find(|record| record.identity == *identity)
                .is_none_or(|record| record.owned_values.is_none())
        })
        .collect()
}

/// The state `raw` a rollback puts back, with the records in `stripped` (by identity; see
/// [`strips_after_rollback`]) left without `owned_values`, `replaced` and `origin_unknown`. Every
/// other field, `hash` included, stays the snapshot's; a record the snapshot does not have is not
/// added. `None` when nothing changes.
pub fn strip_opencode_values(raw: &[u8], stripped: &BTreeSet<String>) -> Option<Vec<u8>> {
    if stripped.is_empty() {
        return None;
    }
    let mut state: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let mut changed = false;
    for entry in state.get_mut("artifacts")?.as_array_mut()? {
        let Some(object) = entry.as_object_mut() else {
            continue;
        };
        if !object
            .get("identity")
            .and_then(serde_json::Value::as_str)
            .is_some_and(|identity| stripped.contains(identity))
        {
            continue;
        }
        for key in ["owned_values", "replaced", "origin_unknown"] {
            changed |= object.remove(key).is_some();
        }
    }
    if !changed {
        return None;
    }
    serde_json::to_vec_pretty(&state).ok()
}

/// The state `raw` an undo puts back (after [`keep_ended_ownership`]), with each record of
/// `opencode.json` and `tui.json` owning only what the file, as the undo left it, holds with the
/// owned digest (see [`end_changed_paths`]): a path the undo took out is not the app's, and its
/// earlier value stays. A file that cannot be read strictly keeps the record as it is. `None` when
/// nothing changes. A retried undo finds the same files and writes the same bytes.
pub fn end_opencode_ownership_the_files_lack(
    raw: &[u8],
    workspace_root: &Path,
    home: &Path,
) -> Option<Vec<u8>> {
    let mut state: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let mut changed = false;
    for entry in state.get_mut("artifacts")?.as_array_mut()? {
        let Ok(record) = serde_json::from_value::<ManagedArtifactRecord>(entry.clone()) else {
            continue;
        };
        let Ok(artifact) = crate::managed_bootstrap::artifact_from_identity(&record.identity)
        else {
            continue;
        };
        let Some(mut values) = EarlierValues::of(&record).filter(|_| is_opencode_file(&artifact))
        else {
            continue;
        };
        if !values.lists_a_path() {
            continue;
        }
        let Some(file) = artifact
            .resolve_dest(home, workspace_root)
            .ok()
            .and_then(|dest| read_opencode_file_paths(&artifact, &dest))
        else {
            continue;
        };
        let before = values.clone();
        end_changed_paths(&mut values, &file);
        if values != before {
            put_earlier_values(entry, &values)?;
            changed = true;
        }
    }
    if !changed {
        return None;
    }
    serde_json::to_vec_pretty(&state).ok()
}

/// The state `raw` with the `hash` of its record of `opencode.json` set to `hash` and every other
/// field as it is. `None` when the state cannot be read or has no such record.
pub fn with_opencode_config_hash(raw: &[u8], hash: &str) -> Option<Vec<u8>> {
    let mut state: serde_json::Value = serde_json::from_slice(raw).ok()?;
    let entry = state
        .get_mut("artifacts")?
        .as_array_mut()?
        .iter_mut()
        .find(|entry| {
            serde_json::from_value::<ManagedArtifactRecord>((*entry).clone()).is_ok_and(|record| {
                crate::managed_bootstrap::artifact_from_identity(&record.identity)
                    .is_ok_and(|artifact| artifact == ArtifactId::OpenCodeConfig)
            })
        })?;
    entry
        .as_object_mut()?
        .insert("hash".into(), serde_json::Value::String(hash.to_string()));
    serde_json::to_vec_pretty(&state).ok()
}

fn is_opencode_file(artifact: &ArtifactId) -> bool {
    matches!(
        artifact,
        ArtifactId::OpenCodeConfig | ArtifactId::OpenCodeTui
    )
}

fn is_opencode_record(record: &ManagedArtifactRecord) -> bool {
    crate::managed_bootstrap::artifact_from_identity(&record.identity)
        .is_ok_and(|artifact| is_opencode_file(&artifact))
}

/// What a record of `opencode.json` or `tui.json` an undo puts back (`record`, from the state
/// before the undone transaction) keeps, against the record it replaces (`now`): a path stays
/// owned while `now` owns it or the undo put it back (`put_back`); an earlier value stays while
/// its path stays owned or `now` still holds the same entry (the path is gone from the file);
/// a path of unknown origin stays while it is owned. `None` when nothing changes, and for a
/// record of an older version (it owns nothing).
fn kept_by_undo(
    record: &ManagedArtifactRecord,
    now: Option<&ManagedArtifactRecord>,
    put_back: &[String],
) -> Option<EarlierValues> {
    if !is_opencode_record(record) {
        return None;
    }
    let before = EarlierValues::of(record)?;
    let now = now.and_then(EarlierValues::of).unwrap_or_default();
    let mut kept = before.clone();
    let EarlierValues {
        owned,
        replaced,
        origin_unknown,
    } = &mut kept;
    owned.retain(|path, _| now.owned.contains_key(path) || put_back.contains(path));
    replaced
        .retain(|path, entry| owned.contains_key(path) || now.replaced.get(path) == Some(&*entry));
    origin_unknown.retain(|path| owned.contains_key(path));
    (kept != before).then_some(kept)
}

/// The managed paths a file of `opencode.json` or `tui.json` holds, each with the digest of its
/// value (see [`crate::claude_settings::value_digest`]); an object the app may create
/// (`mcp`, `agent`, `agent.<name>`) is listed with [`created_object_digest`] and in `objects`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Paths {
    values: crate::claude_settings::Owned,
    objects: BTreeSet<String>,
}

/// The objects of `opencode.json` (`mcp`, `agent`, `agent.<name>`) the record kept in
/// `workspace_root` says the app created: a write may drop only those once it leaves them empty.
/// None without a record, and for a record of an older version, which never said who created an
/// object.
pub(crate) fn opencode_created_objects(workspace_root: &Path) -> BTreeSet<String> {
    let identity = artifact_identity(&ArtifactId::OpenCodeConfig);
    read_managed_state(workspace_root)
        .and_then(|state| {
            state
                .artifacts
                .into_iter()
                .find(|record| record.identity == identity)
        })
        .and_then(|record| record.owned_values)
        .map(|owned| {
            let created = created_object_digest();
            owned
                .into_iter()
                .filter(|(_, digest)| *digest == created)
                .map(|(path, _)| path)
                .collect()
        })
        .unwrap_or_default()
}

/// The paths of `config`, a file of `artifact` (`opencode.json` or `tui.json`).
pub(crate) fn opencode_file_paths(
    artifact: &ArtifactId,
    config: &serde_json::Map<String, serde_json::Value>,
) -> Paths {
    let mut paths = Paths::default();
    if *artifact == ArtifactId::OpenCodeTui {
        for key in crate::opencode_tui::managed_keys().unwrap_or_default() {
            if key == "$schema" {
                continue;
            }
            if let Some(value) = config.get(key) {
                paths
                    .values
                    .insert(key.clone(), crate::claude_settings::value_digest(value));
            }
        }
        return paths;
    }
    for (path, value) in crate::commands::managed_opencode_paths(config) {
        if path == "$schema" {
            continue;
        }
        let digest = match value {
            Some(value) => crate::claude_settings::value_digest(value),
            None => {
                paths.objects.insert(path.clone());
                created_object_digest()
            }
        };
        paths.values.insert(path, digest);
    }
    paths
}

/// The per-path part of a record of `opencode.json` or `tui.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct EarlierValues {
    owned: crate::claude_settings::Owned,
    replaced: BTreeMap<String, ReplacedValue>,
    origin_unknown: BTreeSet<String>,
}

impl EarlierValues {
    /// What `record` knows per path; `None` for a record of an older version (no `owned_values`).
    fn of(record: &ManagedArtifactRecord) -> Option<Self> {
        // Schema is written by OpenCode itself; even records from earlier builds cannot own it.
        let mut values = Self {
            owned: record.owned_values.clone()?,
            replaced: record.replaced.clone(),
            origin_unknown: record.origin_unknown.clone(),
        };
        values.owned.remove("$schema");
        values.replaced.remove("$schema");
        values.origin_unknown.remove("$schema");
        Some(values)
    }

    fn lists_a_path(&self) -> bool {
        !self.owned.is_empty() || !self.replaced.is_empty() || !self.origin_unknown.is_empty()
    }

    fn put_into(self, record: &mut ManagedArtifactRecord) {
        record.owned_values = Some(self.owned);
        record.replaced = self.replaced;
        record.origin_unknown = self.origin_unknown;
    }
}

/// What a record that knew `previous` (`None`: no record) knows after a write that turned the
/// file `before` into `after`, in transaction `transaction`, path by path:
///
/// - a path the file did not hold is the app's from now on;
/// - a value equal to the one the app writes is never adopted;
/// - the app's own value it writes over is the app's, with the new digest;
/// - any other value it writes over is the app's from now on, and the record points to the earlier
///   value: its digest and this transaction, whose backup holds `before`.
///
/// An object the app writes into (`mcp`, `agent`, `agent.<name>`) is the app's only when this write
/// created it. A path the record listed and `before` no longer holds as the app wrote it was the
/// user's before this write (see [`end_changed_paths`]).
fn after_write(
    previous: Option<EarlierValues>,
    before: &Paths,
    after: &Paths,
    transaction: &str,
) -> EarlierValues {
    after_write_putting_back(previous, before, after, transaction, &[])
}

/// [`after_write`] for a write that also put the user's earlier value back at the paths in
/// `restored` (stale models, see [`opencode_removal::stale_models`]): the value there is the
/// user's, so the write does not make it the app's, and the ownership of the path ends with the
/// app's value. A listed path the write left as it was stays as the record had it.
fn after_write_putting_back(
    previous: Option<EarlierValues>,
    before: &Paths,
    after: &Paths,
    transaction: &str,
    restored: &[String],
) -> EarlierValues {
    let mut values = previous.unwrap_or_default();
    end_changed_paths(&mut values, before);
    for (path, digest) in &after.values {
        let owned_before = values.owned.contains_key(path);
        match before.values.get(path) {
            None => {}
            Some(_) if owned_before && restored.contains(path) => continue,
            Some(_) if owned_before => {}
            Some(earlier) if earlier == digest || after.objects.contains(path) => continue,
            Some(earlier) => {
                values.replaced.insert(
                    path.clone(),
                    ReplacedValue {
                        digest: earlier.clone(),
                        transaction: transaction.to_string(),
                    },
                );
                values.origin_unknown.remove(path);
            }
        }
        values.owned.insert(path.clone(), digest.clone());
    }
    end_changed_paths(&mut values, after);
    values
}

/// What a record of an older version (one without `owned_values`, so it knows nothing per path)
/// knows after the first write of this version, as [`after_write`] with one difference: a value
/// the app writes over may be one an older version wrote. So every path this write sets (`set`,
/// see [`opencode_written_paths`]) that the file already held is the app's from now on and of
/// unknown origin, equal or not, never a value of the user's. A path the write does not set (a
/// `model` no override sets, the user's own role model) and an object that was there stay as they
/// are. The Playwright entry is the exception: it holds the app's own paths and pinned version, and
/// the planner writes over a recorded file only while its record holds, so the entry is the app's,
/// with no mark.
fn after_older_write(before: &Paths, after: &Paths, set: &BTreeSet<String>) -> EarlierValues {
    const PLAYWRIGHT: &str = "mcp.playwright";
    let mut values = EarlierValues::default();
    for (path, digest) in &after.values {
        match before.values.get(path) {
            None => {}
            Some(_) if after.objects.contains(path) || !set.contains(path) => continue,
            Some(_) if path == PLAYWRIGHT => {}
            Some(_) => {
                values.origin_unknown.insert(path.clone());
            }
        }
        values.owned.insert(path.clone(), digest.clone());
    }
    end_changed_paths(&mut values, after);
    values
}

/// The managed paths a write of `artifact` sets in this apply: those of the projection the merge
/// writes, rendered from the template and the saved model override as the apply renders them
/// (`tui.json`: the template's managed keys). The user's own role models, which the merge keeps,
/// and a `model` or `small_model` no override sets are not among them. `None` when the template
/// cannot be read.
fn opencode_written_paths<R: SourceRoot + ?Sized>(
    artifact: &ArtifactId,
    bundled_root: &R,
    home: &Path,
) -> Option<BTreeSet<String>> {
    let source = artifact.resolve_source(bundled_root)?;
    if *artifact == ArtifactId::OpenCodeTui {
        let template = crate::opencode_tui::bundled(&source).ok()?;
        let keys = crate::opencode_tui::managed_keys().ok()?;
        return Some(
            crate::opencode_tui::managed_projection(&template, keys)
                .keys()
                .cloned()
                .collect(),
        );
    }
    let template: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(source).ok()?).ok()?;
    let rendered = crate::commands::render_expected_opencode_config(&template, home)?;
    let managed = crate::commands::extract_managed_opencode_config(&rendered);
    Some(
        crate::commands::managed_opencode_paths(managed.as_object()?)
            .into_iter()
            .filter_map(|(path, value)| value.map(|_| path))
            .collect(),
    )
}

/// Ends the ownership of each path `file` no longer holds with the owned digest. A path the file
/// holds with another value is the user's: its earlier value goes with it, nothing is to be put
/// back over theirs. A path that is gone from the file keeps its earlier value, the only pointer
/// to the one the app wrote over.
fn end_changed_paths(values: &mut EarlierValues, file: &Paths) {
    let EarlierValues {
        owned,
        replaced,
        origin_unknown,
    } = values;
    owned.retain(|path, digest| match file.values.get(path) {
        Some(installed) if installed == digest => true,
        Some(_) => {
            replaced.remove(path);
            false
        }
        None => false,
    });
    replaced.retain(|path, _| owned.contains_key(path) || !file.values.contains_key(path));
    origin_unknown.retain(|path| owned.contains_key(path));
}

/// The paths of the file of `artifact` at `path`, read in memory with the strict reader of the
/// MCP files; an empty set when there is no file. `None` for a link, a file that is not strict
/// JSON or not an object: nothing is decided from it. No text of the file leaves this function.
fn read_opencode_file_paths(artifact: &ArtifactId, path: &Path) -> Option<Paths> {
    let config = crate::light_mcp::read_object(path).ok()?;
    Some(opencode_file_paths(artifact, &config.unwrap_or_default()))
}

/// The records of `opencode.json` and `tui.json` after any apply. A write records, path by path,
/// what it added and what it wrote over (see [`after_write`], and [`after_older_write`] for the
/// first write over a record of an older version), from this transaction's backup of the file (the
/// file as it was) and the file it left; the backup is read only for a write. A record that lists
/// a path follows the file as it is now (see [`end_changed_paths`]), the file read only then. A
/// record that only proves the file was already the app's (`NoChange`) owns nothing. A record of
/// an older version is left as it is until a write. Without a write, a file that cannot be read
/// strictly keeps the record as it was; after a write that cannot be read (the backup or the file
/// it left), the record knows nothing per path, as one of an older version.
/// A removal of the app's values records no value as the app's: it only ends what the file, as
/// the removal left it, no longer holds.
fn record_opencode_values<R: SourceRoot + ?Sized>(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    bundled_root: &R,
    previous: Option<&ManagedState>,
    operations: &[crate::setup_transaction::ArtifactManifestOperation],
    runtime_root: &Path,
    home: &Path,
    transaction: Option<Transaction<'_>>,
) {
    use crate::setup_lifecycle::OperationKind;
    for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
        let identity = artifact_identity(&artifact);
        let Some(record) = records.get_mut(&identity) else {
            continue;
        };
        let before = previous
            .into_iter()
            .flat_map(|state| state.artifacts.iter())
            .find(|record| record.identity == identity);
        let known = before.and_then(EarlierValues::of);
        let operation = operations.iter().find(|operation| {
            operation.artifact == artifact
                && matches!(
                    operation.kind,
                    OperationKind::Create | OperationKind::Update
                )
        });
        let Some(operation) = operation else {
            match (before, known) {
                // An adoption: the file proves nothing about who wrote its values.
                (None, _) => record.owned_values = Some(Default::default()),
                (Some(_), Some(mut known)) if known.lists_a_path() => {
                    let file = artifact
                        .resolve_dest(home, runtime_root)
                        .ok()
                        .and_then(|dest| read_opencode_file_paths(&artifact, &dest));
                    if let Some(file) = file {
                        end_changed_paths(&mut known, &file);
                        known.put_into(record);
                    }
                }
                _ => {}
            }
            continue;
        };
        // A removal of the app's values (it carries the paths it changed): a path it took out or
        // put back is not the app's any more, and every path it left stays as it was, all decided
        // by the file as the removal left it. A record without per-path fields keeps none. The
        // role models stay the record's proof of what the app wrote: a role model the removal left
        // (of unknown origin, or not provable) is still the app's. Only that removal gives these
        // files leaves of its own (`setup_transaction::opencode_plan_when_off`, and the same
        // removal on uninstall); the leaves of a regular write, the stale models it took out or
        // put back, are marked as such and recorded with the write below.
        let restored: &[String] = match &operation.settings_leaves {
            Some(leaves) if leaves.of_write => &leaves.restored,
            _ => &[],
        };
        if operation
            .settings_leaves
            .as_ref()
            .is_some_and(|leaves| !leaves.of_write)
        {
            if let Some(mut known) = known {
                let file = artifact
                    .resolve_dest(home, runtime_root)
                    .ok()
                    .and_then(|dest| read_opencode_file_paths(&artifact, &dest));
                if let Some(file) = file {
                    end_changed_paths(&mut known, &file);
                    known.put_into(record);
                }
            }
            if let Some(before) = before {
                record.role_models = before.role_models.clone();
            }
            record.after_removal = true;
            continue;
        }
        let written = transaction.and_then(|transaction| {
            let backup = match &operation.backup_rel {
                None => None,
                Some(rel) => {
                    let backup = transaction.backup_dir.join(rel);
                    if !is_plain_relative(rel)
                        || crate::setup_transaction::check_backup_trusted(
                            &backup,
                            transaction.backup_dir,
                        )
                        .is_err()
                    {
                        return None;
                    }
                    Some(backup)
                }
            };
            let file_before = match &backup {
                None => Paths::default(),
                Some(backup) => read_opencode_file_paths(&artifact, backup)?,
            };
            let dest = artifact.resolve_dest(home, runtime_root).ok()?;
            let file_after = read_opencode_file_paths(&artifact, &dest)?;
            Some(match (before, known.clone()) {
                // The first write after a removal records as one over a file without a record:
                // every value it goes over that is not equal to the app's is pointed to.
                (Some(before), None) if before.after_removal => {
                    after_write(None, &file_before, &file_after, transaction.id)
                }
                (Some(_), None) => {
                    let set = opencode_written_paths(&artifact, bundled_root, home)?;
                    after_older_write(&file_before, &file_after, &set)
                }
                (_, known) => after_write_putting_back(
                    known,
                    &file_before,
                    &file_after,
                    transaction.id,
                    restored,
                ),
            })
        });
        // A write the pass could not read leaves the record knowing nothing per path (the older
        // form the record was rebuilt in): its earlier fields describe a file that is gone.
        if let Some(written) = written {
            written.put_into(record);
        }
    }
}

/// Whether `rel` names a file inside a folder it is joined to: a non-empty path of plain names.
/// The trust check of a backup looks at the file itself, not where it is, and `join` would
/// leave the folder for an absolute path, a parent step or (on Windows) a drive prefix.
fn is_plain_relative(rel: &str) -> bool {
    !rel.is_empty()
        && Path::new(rel)
            .components()
            .all(|component| matches!(component, std::path::Component::Normal(_)))
}

/// The paths the undo of a write of `opencode.json` or `tui.json` (`artifact`) puts back: the ones
/// the write's backup (`backup_rel` in `backup_dir`; none for a write that created the file) holds
/// and the file lacks now, a `model` or `small_model` the write took out among them. Decided before
/// the undo writes, so a path the undo then leaves out is not the app's afterwards either (see
/// [`end_opencode_ownership_the_files_lack`]); nothing when either file cannot be read strictly.
pub(crate) fn opencode_put_back_by_undo(
    artifact: &ArtifactId,
    backup_rel: Option<&str>,
    backup_dir: &Path,
    workspace_root: &Path,
    home: &Path,
) -> Vec<String> {
    let Some(rel) = backup_rel.filter(|rel| is_plain_relative(rel)) else {
        return Vec::new();
    };
    let backup = backup_dir.join(rel);
    if crate::setup_transaction::check_backup_trusted(&backup, backup_dir).is_err() {
        return Vec::new();
    }
    let current = artifact
        .resolve_dest(home, workspace_root)
        .ok()
        .and_then(|dest| read_opencode_file_paths(artifact, &dest));
    let (Some(backup), Some(current)) = (read_opencode_file_paths(artifact, &backup), current)
    else {
        return Vec::new();
    };
    backup
        .values
        .into_keys()
        .filter(|path| !current.values.contains_key(path))
        .collect()
}

pub(crate) mod opencode_removal;

/// Test helper: for the records of `opencode.json` and `tui.json` and the files as they are now,
/// every `replaced` path is owned or absent from the file, every `origin_unknown` path is owned,
/// and no path is in both.
#[cfg(test)]
pub(crate) fn assert_earlier_values_invariant(workspace_root: &Path, home: &Path) {
    let Some(state) = read_managed_state(workspace_root) else {
        return;
    };
    for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
        let identity = artifact_identity(&artifact);
        let Some(record) = state.artifacts.iter().find(|r| r.identity == identity) else {
            continue;
        };
        let dest = artifact.resolve_dest(home, workspace_root).expect("dest");
        let file = match crate::light_mcp::read_object(&dest) {
            Ok(config) => opencode_file_paths(&artifact, &config.unwrap_or_default()),
            Err(_) => continue,
        };
        let owned = record.owned_values.clone().unwrap_or_default();
        for (path, digest) in &owned {
            assert_eq!(
                file.values.get(path),
                Some(digest),
                "{identity}: {path} is owned with a digest the file does not hold"
            );
        }
        for path in record.replaced.keys() {
            assert!(
                owned.contains_key(path) || !file.values.contains_key(path),
                "{identity}: replaced {path} is neither owned nor absent"
            );
            assert!(
                !record.origin_unknown.contains(path),
                "{identity}: {path} is replaced and of unknown origin"
            );
        }
        for path in &record.origin_unknown {
            assert!(
                owned.contains_key(path),
                "{identity}: {path} of unknown origin is not owned"
            );
        }
    }
}

/// While the installed `opencode.json` is what an install makes of it, the role models it holds
/// for the app are the ones the override pins: record those, and only those, as written by the
/// app. A file that differs keeps the roles it had: what the app wrote is still unchanged there.
fn record_opencode_role_models<R: SourceRoot + ?Sized>(
    records: &mut HashMap<String, ManagedArtifactRecord>,
    bundled_root: &R,
    runtime_root: &Path,
    home: &Path,
) {
    let artifact = ArtifactId::OpenCodeConfig;
    let Some(record) = records.get_mut(&artifact_identity(&artifact)) else {
        return;
    };
    let current =
        setup_fingerprint::artifact_installed_managed_digest(&artifact, runtime_root, home)
            .is_ok_and(|installed| {
                installed != setup_fingerprint::ABSENT_DIGEST
                    && setup_fingerprint::artifact_effective_source_digest(
                        &artifact,
                        bundled_root,
                        runtime_root,
                        home,
                    )
                    .is_ok_and(|source| source == installed)
            });
    if current {
        record.role_models = crate::commands::pinned_role_models(home);
    }
}

/// Collect canonical harness artifact IDs for all managed surfaces. The skill files are those of
/// the roots in `scope`.
pub fn canonical_harness_artifacts<R: SourceRoot + ?Sized>(
    workspace_root: &R,
    scope: &SkillScope,
) -> Result<Vec<ArtifactId>, String> {
    let surfaces: Vec<SetupSurfaceId> = SetupSurfaceId::ALL
        .iter()
        .filter(|s| !matches!(s, SetupSurfaceId::WorkspaceBundle))
        .copied()
        .collect();
    let mut artifacts = Vec::new();
    let mut seen = HashSet::new();
    for surface in surfaces {
        for artifact in expand_surface(surface, workspace_root, scope)? {
            if seen.insert(artifact.clone()) {
                artifacts.push(artifact);
            }
        }
    }
    Ok(artifacts)
}

/// Logical identities for all current canonical artifacts (from the bundle and the packs). A recorded
/// artifact that is not among them is stale: that includes a skill file in a root `scope` no
/// longer wants.
pub fn canonical_artifact_identities<R: SourceRoot + ?Sized>(
    bundled_root: &R,
    scope: &SkillScope,
) -> Result<HashSet<String>, String> {
    let mut ids = HashSet::new();
    for artifact in canonical_harness_artifacts(bundled_root, scope)? {
        ids.insert(artifact_identity(&artifact));
    }
    // The marker stays canonical, so its record is never stale and it is never removed. The old
    // copies of the bundle are not: their records are stale removals.
    ids.insert(workspace_file_identity(
        crate::commands::retired_workspace_files::LEGACY_MARKER_REL,
    ));
    Ok(ids)
}

/// Identities of the recorded files of the skills in `held`, any root. They are not canonical, yet
/// they must not be treated as stale either (see `skill_sources`).
pub fn held_skill_identities(
    held: &HashSet<&str>,
    records: &[ManagedArtifactRecord],
) -> HashSet<String> {
    if held.is_empty() {
        return HashSet::new();
    }
    records
        .iter()
        .filter(|record| {
            crate::managed_bootstrap::artifact_from_identity(&record.identity)
                .ok()
                .and_then(|artifact| artifact.as_skill_file())
                .is_some_and(|file| held.contains(file.skill.as_str()))
        })
        .map(|record| record.identity.clone())
        .collect()
}

/// The bundle alone, with the skill catalog discovered once for the whole computation instead of
/// once per `SKILL.md` lookup. Same answers as [`BundleOnly`].
struct CatalogOnce<'a> {
    root: &'a Path,
    skills: std::cell::OnceCell<Option<Vec<crate::skill_discovery::DiscoveredSkill>>>,
}

impl SourceRoot for CatalogOnce<'_> {
    fn bundle(&self) -> &Path {
        self.root
    }
    fn catalog(&self) -> Result<Vec<crate::skill_sources::CatalogSkill>, String> {
        BundleOnly(self.root).catalog()
    }
    fn skill_md(&self, name: &str) -> PathBuf {
        self.skills
            .get_or_init(|| crate::skill_discovery::discover_skill_catalog(self.root).ok())
            .as_ref()
            .and_then(|skills| skills.iter().find(|skill| skill.name == name))
            .map(|skill| skill.skill_md_path.clone())
            .unwrap_or_else(|| self.root.join("skills").join(name).join("SKILL.md"))
    }
    fn skill_dir(&self, name: &str) -> PathBuf {
        BundleOnly(self.root).skill_dir(name)
    }
}

pub fn compute_bundled_version(
    _workspace_root: &Path,
    home: &Path,
    bundled_root: &Path,
) -> Result<String, String> {
    let mut input = Vec::new();
    // The fingerprint of the bundle must not move with the settings: every root counts. Packs
    // are not part of the bundle, so they do not move it either.
    let bundle = CatalogOnce {
        root: bundled_root,
        skills: std::cell::OnceCell::new(),
    };
    for artifact in canonical_harness_artifacts(&bundle, &SkillScope::all())? {
        let digest = setup_fingerprint::artifact_source_digest(&artifact, &bundle, home)?;
        input.extend_from_slice(artifact_identity(&artifact).as_bytes());
        input.push(0);
        input.extend_from_slice(digest.as_bytes());
        input.push(0xff);
    }
    Ok(crate::stable_digest::bytes(&input))
}

/// Build managed records from current installed state after a successful update.
#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("managed-state-{label}-{nonce}"))
    }

    #[test]
    fn round_trip_managed_state() {
        let root = temp_dir("round-trip");
        fs::create_dir_all(root.join(crate::workspace_layout::STATE_DIR)).unwrap();
        let state = ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: crate::stable_digest::bytes(b"bundle"),
            artifacts: vec![ManagedArtifactRecord {
                identity: "workspace:file:README.md".into(),
                hash: crate::stable_digest::bytes(b"artifact"),
                surface: None,
                role_models: Default::default(),
                replaced: Default::default(),
                origin_unknown: Default::default(),
                after_removal: false,
                owned_values: None,
            }],
        };
        write_managed_state_atomic(&root, &state).unwrap();
        let read = read_managed_state(&root).expect("read back");
        assert_eq!(read, state);
    }

    fn skill_md(root: crate::skill_roots::SkillRoot, name: &str) -> ArtifactId {
        ArtifactId::skill_md(
            root,
            crate::artifact_registry::SkillName::new(name).unwrap(),
        )
    }

    fn record(identity: &str, bytes: &[u8]) -> ManagedArtifactRecord {
        ManagedArtifactRecord {
            identity: identity.to_string(),
            hash: crate::stable_digest::bytes(bytes),
            surface: Some("claude_skills".into()),
            role_models: Default::default(),
            replaced: Default::default(),
            origin_unknown: Default::default(),
            after_removal: false,
            owned_values: None,
        }
    }

    #[test]
    fn records_under_legacy_skill_identities_are_read_under_the_skill_file_identity() {
        use crate::skill_roots::SkillRoot;
        let root = temp_dir("legacy-identities");
        let cases = [
            ("ClaudeSkill", SkillRoot::Claude),
            ("OpenCodeSkill", SkillRoot::OpenCode),
            ("CodexSkill", SkillRoot::CodexHome),
            ("CursorSkill", SkillRoot::Cursor),
            ("CodexLegacySkill", SkillRoot::Agents),
        ];
        let mut artifacts: Vec<ManagedArtifactRecord> = cases
            .iter()
            .map(|(variant, _)| record(&format!(r#"{{"type":"{variant}","name":"tdd"}}"#), b"tdd"))
            .collect();
        artifacts.push(record("workspace:file:README.md", b"readme"));
        artifacts.push(record(
            &artifact_identity(&ArtifactId::ClaudeRules),
            b"rules",
        ));
        write_managed_state_atomic(
            &root,
            &ManagedState {
                schema_version: MANAGED_STATE_SCHEMA_VERSION,
                bundled_version: crate::stable_digest::bytes(b"bundle"),
                artifacts,
            },
        )
        .unwrap();

        let read = read_managed_state(&root).expect("state");
        let identities: Vec<&str> = read
            .artifacts
            .iter()
            .map(|record| record.identity.as_str())
            .collect();
        for (_, skill_root) in &cases {
            let current = artifact_identity(&skill_md(*skill_root, "tdd"));
            assert!(identities.contains(&current.as_str()), "{current}");
        }
        assert!(identities.contains(&"workspace:file:README.md"));
        assert!(identities.contains(&artifact_identity(&ArtifactId::ClaudeRules).as_str()));
        assert_eq!(read.artifacts.len(), 7);
        assert!(
            read.artifacts
                .iter()
                .all(|record| !record.identity.contains("Skill\",")),
            "no legacy identity is left: {identities:?}"
        );
        // The hash and surface of the record are untouched.
        let claude = artifact_identity(&skill_md(SkillRoot::Claude, "tdd"));
        let kept = read
            .artifacts
            .iter()
            .find(|r| r.identity == claude)
            .unwrap();
        assert_eq!(kept.hash, crate::stable_digest::bytes(b"tdd"));
        assert_eq!(kept.surface.as_deref(), Some("claude_skills"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn when_a_file_is_recorded_under_both_identities_the_first_record_wins() {
        use crate::skill_roots::SkillRoot;
        let root = temp_dir("both-identities");
        let current = artifact_identity(&skill_md(SkillRoot::Claude, "tdd"));
        write_managed_state_atomic(
            &root,
            &ManagedState {
                schema_version: MANAGED_STATE_SCHEMA_VERSION,
                bundled_version: crate::stable_digest::bytes(b"bundle"),
                artifacts: vec![
                    record(r#"{"type":"ClaudeSkill","name":"tdd"}"#, b"first"),
                    record(&current, b"second"),
                ],
            },
        )
        .unwrap();
        let read = read_managed_state(&root).expect("state");
        assert_eq!(read.artifacts.len(), 1);
        assert_eq!(read.artifacts[0].identity, current);
        assert_eq!(
            read.artifacts[0].hash,
            crate::stable_digest::bytes(b"first")
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn an_undo_keeps_ended_ownership_and_a_retry_writes_the_same_bytes() {
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let state = |owned: &[&str]| ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: digest("bundle"),
            artifacts: vec![ManagedArtifactRecord {
                identity: artifact_identity(&ArtifactId::ClaudeSettings),
                hash: setup_fingerprint::ABSENT_DIGEST.to_string(),
                surface: Some("claude_config".into()),
                role_models: Default::default(),
                replaced: Default::default(),
                origin_unknown: Default::default(),
                after_removal: false,
                owned_values: Some(
                    owned
                        .iter()
                        .map(|path| (path.to_string(), digest(path)))
                        .collect(),
                ),
            }],
        };
        let previous = serde_json::to_vec_pretty(&state(&[
            "skillOverrides.retro",
            "skillOverrides.grill-me",
            "skillOverrides.orchestrate",
        ]))
        .unwrap();
        // The replaced state ended retro; the undo put orchestrate back.
        let current = state(&["skillOverrides.grill-me"]);
        let put_back: BTreeMap<String, Vec<String>> = [(
            artifact_identity(&ArtifactId::ClaudeSettings),
            vec!["skillOverrides.orchestrate".to_string()],
        )]
        .into();
        let adjusted =
            keep_ended_ownership(&previous, Some(&current), &put_back).expect("adjusted");
        let restored: ManagedState = serde_json::from_slice(&adjusted).unwrap();
        let owned: Vec<&String> = restored.artifacts[0]
            .owned_values
            .as_ref()
            .unwrap()
            .keys()
            .collect();
        assert_eq!(
            owned,
            ["skillOverrides.grill-me", "skillOverrides.orchestrate"]
        );
        // A retry reads the snapshot from the backup again and finds the adjusted state in place:
        // it writes the same bytes.
        assert_eq!(
            keep_ended_ownership(&previous, Some(&restored), &put_back),
            Some(adjusted.clone())
        );
        // Nothing ended: the snapshot goes back as it is.
        assert_eq!(
            keep_ended_ownership(
                &previous,
                Some(&serde_json::from_slice(&previous).unwrap()),
                &BTreeMap::new()
            ),
            None
        );
    }

    #[test]
    fn an_undo_keeps_the_end_of_opencode_ownership_and_the_record_hash() {
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let state = |owned: &[&str], replaced: &[&str]| ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: digest("bundle"),
            artifacts: vec![ManagedArtifactRecord {
                identity: artifact_identity(&ArtifactId::OpenCodeConfig),
                hash: digest("projection"),
                surface: Some("open_code_config".into()),
                role_models: Default::default(),
                owned_values: Some(owned.iter().map(|p| (p.to_string(), digest(p))).collect()),
                replaced: replaced
                    .iter()
                    .map(|p| {
                        (
                            p.to_string(),
                            ReplacedValue {
                                digest: digest("earlier"),
                                transaction: "1".into(),
                            },
                        )
                    })
                    .collect(),
                origin_unknown: Default::default(),
                after_removal: false,
            }],
        };
        let previous =
            serde_json::to_vec_pretty(&state(&["share", "permission"], &["share", "permission"]))
                .unwrap();
        // The user changed `share` since: the state the undo replaces no longer owns it.
        let current = state(&["permission"], &["permission"]);
        let adjusted =
            keep_ended_ownership(&previous, Some(&current), &BTreeMap::new()).expect("adjusted");
        let restored: ManagedState = serde_json::from_slice(&adjusted).unwrap();
        assert_eq!(restored, current);
        assert_eq!(restored.artifacts[0].hash, digest("projection"));
        assert_eq!(
            keep_ended_ownership(&previous, Some(&restored), &BTreeMap::new()),
            Some(adjusted)
        );
    }

    #[test]
    fn owned_values_are_additive_and_an_older_reader_loses_nothing_else() {
        // The record as versions before `owned_values` read it.
        #[derive(Serialize, Deserialize)]
        struct OlderRecord {
            identity: String,
            hash: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            surface: Option<String>,
            #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
            role_models: BTreeMap<String, String>,
        }
        let record = ManagedArtifactRecord {
            identity: artifact_identity(&ArtifactId::ClaudeSettings),
            hash: crate::stable_digest::bytes(b"attribution"),
            surface: Some("claude_config".into()),
            role_models: [("build".to_string(), "model".to_string())].into(),
            replaced: Default::default(),
            origin_unknown: Default::default(),
            after_removal: false,
            owned_values: Some(
                [(
                    "skillOverrides.retro".to_string(),
                    crate::stable_digest::bytes(b"value"),
                )]
                .into(),
            ),
        };
        let written = serde_json::to_value(&record).unwrap();
        assert_eq!(
            written["owned_values"]["skillOverrides.retro"],
            crate::stable_digest::bytes(b"value").as_str()
        );
        let older: OlderRecord = serde_json::from_value(written).expect("older reader");
        let rewritten: ManagedArtifactRecord =
            serde_json::from_value(serde_json::to_value(&older).unwrap()).unwrap();
        assert_eq!(
            rewritten,
            ManagedArtifactRecord {
                owned_values: None,
                ..record.clone()
            }
        );
        // A record without the field reads as one that owns no such leaf.
        let mut without = record;
        without.owned_values = None;
        assert!(serde_json::to_value(&without)
            .unwrap()
            .get("owned_values")
            .is_none());
    }

    fn config_paths(config: serde_json::Value) -> Paths {
        opencode_file_paths(
            &ArtifactId::OpenCodeConfig,
            config.as_object().expect("an object"),
        )
    }

    fn value_digest(value: serde_json::Value) -> String {
        crate::claude_settings::value_digest(&value)
    }

    fn earlier(value: serde_json::Value, transaction: &str) -> ReplacedValue {
        ReplacedValue {
            digest: value_digest(value),
            transaction: transaction.to_string(),
        }
    }

    #[test]
    fn a_write_owns_what_it_adds_and_points_to_the_values_it_replaces() {
        use serde_json::json;
        let before = config_paths(json!({
            "share": "manual",
            "snapshot": true,
            "agent": {"repo-scout": {"description": "mine"}},
            "provider": {"mine": {}},
        }));
        let after = config_paths(json!({
            "share": "disabled",
            "snapshot": true,
            "agent": {
                "repo-scout": {"description": "mine", "model": "cheap/fast"},
                "plan": {"permission": {"edit": "deny"}},
            },
            "mcp": {"playwright": {"command": ["npx"]}},
            "provider": {"mine": {}},
        }));
        let written = after_write(None, &before, &after, "1");
        let owned: Vec<&str> = written.owned.keys().map(String::as_str).collect();
        // `snapshot` already held the app's value and `agent.repo-scout` was the user's object.
        assert_eq!(
            owned,
            [
                "agent.plan",
                "agent.plan.permission",
                "agent.repo-scout.model",
                "mcp",
                "mcp.playwright",
                "share",
            ]
        );
        assert_eq!(written.owned["share"], value_digest(json!("disabled")));
        assert_eq!(written.owned["mcp"], created_object_digest());
        assert_eq!(
            written.replaced,
            [("share".to_string(), earlier(json!("manual"), "1"))].into()
        );
        assert!(written.origin_unknown.is_empty());
    }

    #[test]
    fn a_later_write_keeps_the_first_earlier_value_and_follows_the_apps_new_one() {
        use serde_json::json;
        let user = config_paths(json!({"share": "manual", "permission": {"bash": "allow"}}));
        let first = config_paths(json!({"share": "disabled", "permission": {"bash": "ask"}}));
        let second = config_paths(json!({"share": "auto", "permission": {"bash": "deny"}}));
        let once = after_write(None, &user, &first, "1");
        let twice = after_write(Some(once.clone()), &first, &second, "2");
        assert_eq!(twice.replaced, once.replaced);
        assert_eq!(twice.replaced["share"], earlier(json!("manual"), "1"));
        assert_eq!(twice.owned["share"], value_digest(json!("auto")));
        assert_eq!(
            twice.owned["permission"],
            value_digest(json!({"bash": "deny"}))
        );
    }

    #[test]
    fn a_reordered_permission_block_is_another_value() {
        use serde_json::json;
        let rules = json!({"*": "ask", "git *": "allow"});
        let reordered = json!({"git *": "allow", "*": "ask"});
        assert_ne!(value_digest(rules.clone()), value_digest(reordered.clone()));
        let written = after_write(
            None,
            &config_paths(json!({ "permission": reordered.clone() })),
            &config_paths(json!({ "permission": rules })),
            "1",
        );
        assert!(written.owned.contains_key("permission"));
        assert_eq!(written.replaced["permission"], earlier(reordered, "1"));
    }

    #[test]
    fn a_value_the_user_changes_is_theirs_and_its_entries_go() {
        use serde_json::json;
        let user = config_paths(json!({"share": "manual", "snapshot": false}));
        let app = config_paths(json!({"share": "disabled", "snapshot": true}));
        let mut record = after_write(None, &user, &app, "1");
        end_changed_paths(
            &mut record,
            &config_paths(json!({"share": "auto", "snapshot": true})),
        );
        assert_eq!(
            record.owned,
            [("snapshot".to_string(), value_digest(json!(true)))].into()
        );
        assert_eq!(
            record.replaced,
            [("snapshot".to_string(), earlier(json!(false), "1"))].into()
        );
    }

    /// The leaf paths of `config`: what a write that renders it sets.
    fn set_paths(config: serde_json::Value) -> BTreeSet<String> {
        let paths = config_paths(config);
        paths
            .values
            .into_keys()
            .filter(|path| !paths.objects.contains(path))
            .collect()
    }

    #[test]
    fn the_first_write_over_an_older_record_never_takes_a_value_for_the_users() {
        use serde_json::json;
        let entry = json!({"command": ["npx", "@playwright/mcp@1"]});
        let before = config_paths(json!({
            "share": "disabled",
            "permission": {"bash": "ask"},
            "model": "mine/main",
            "mcp": {"playwright": entry.clone()},
        }));
        let rendered = json!({
            "share": "auto",
            "permission": {"bash": "ask"},
            "lsp": true,
            "mcp": {"playwright": entry.clone()},
        });
        let after = config_paths(json!({
            "share": "auto",
            "permission": {"bash": "ask"},
            "lsp": true,
            "model": "mine/main",
            "mcp": {"playwright": entry.clone()},
        }));
        let written = after_older_write(&before, &after, &set_paths(rendered.clone()));
        let owned: Vec<&str> = written.owned.keys().map(String::as_str).collect();
        // `lsp` is added; `share` and `permission` were set over values nobody knows the origin
        // of, equal or not; the unchanged Playwright entry is the app's; `model`, which the write
        // does not set, and the `mcp` object that was there stay unowned.
        assert_eq!(owned, ["lsp", "mcp.playwright", "permission", "share"]);
        assert_eq!(
            written.origin_unknown,
            ["permission".to_string(), "share".to_string()].into()
        );
        assert!(written.replaced.is_empty(), "{:?}", written.replaced);

        // An entry that differs is the app's too: the planner wrote over it.
        let newer = json!({"mcp": {"playwright": {"command": ["npx", "x"]}}});
        let changed = after_older_write(&before, &config_paths(newer.clone()), &set_paths(newer));
        assert!(changed.owned.contains_key("mcp.playwright"));
        assert!(changed.replaced.is_empty() && changed.origin_unknown.is_empty());
    }

    #[test]
    fn a_value_of_unknown_origin_stays_so_through_later_template_changes() {
        use serde_json::json;
        let first = after_older_write(
            &config_paths(json!({"share": "manual", "permission": {"bash": "ask"}})),
            &config_paths(json!({"share": "disabled", "permission": {"bash": "ask"}})),
            &set_paths(json!({"share": "disabled", "permission": {"bash": "ask"}})),
        );
        let second = after_write(
            Some(first),
            &config_paths(json!({"share": "disabled", "permission": {"bash": "ask"}})),
            &config_paths(json!({"share": "auto", "permission": {"bash": "deny"}})),
            "2",
        );
        assert_eq!(second.owned["share"], value_digest(json!("auto")));
        // `permission` was equal at the first write and changed at the second: still of unknown
        // origin, never the user's earlier value.
        assert_eq!(
            second.origin_unknown,
            ["permission".to_string(), "share".to_string()].into()
        );
        assert!(second.replaced.is_empty(), "{:?}", second.replaced);
    }

    #[test]
    fn a_later_value_of_the_users_the_app_writes_over_replaces_the_earlier_entry() {
        use serde_json::json;
        // The app wrote over `mine/one` and took its value out again (the entry stays); the user
        // then wrote `mine/two` there, and the app writes over that.
        let mut previous = after_write(
            None,
            &config_paths(json!({"agent": {"inspector": {"model": "mine/one"}}})),
            &config_paths(json!({"agent": {"inspector": {"model": "strong/one"}}})),
            "1",
        );
        end_changed_paths(
            &mut previous,
            &config_paths(json!({"agent": {"inspector": {}}})),
        );
        assert_eq!(
            previous.replaced["agent.inspector.model"],
            earlier(json!("mine/one"), "1")
        );
        let written = after_write(
            Some(previous),
            &config_paths(json!({"agent": {"inspector": {"model": "mine/two"}}})),
            &config_paths(json!({"agent": {"inspector": {"model": "strong/two"}}})),
            "2",
        );
        assert_eq!(
            written.replaced["agent.inspector.model"],
            earlier(json!("mine/two"), "2")
        );
    }

    #[test]
    fn the_undo_of_a_write_puts_back_every_path_the_backup_holds_and_the_file_lacks() {
        let base = temp_dir("put-back");
        let backups = base.join("backups");
        fs::create_dir_all(backups.join("artifacts")).unwrap();
        crate::safe_filesystem::create_private_leaf_directory(&backups).ok();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for dir in [&backups, &backups.join("artifacts")] {
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
            }
        }
        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        let home = base.join("home");
        crate::test_env::set_test_user_dirs(&home);
        let artifact = ArtifactId::OpenCodeConfig;
        let dest = artifact.resolve_dest(&home, &base).unwrap();
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, r#"{"share":"auto"}"#).unwrap();
        let backup = backups.join("artifacts/opencode-config");
        fs::write(
            &backup,
            r#"{"share":"auto","model":"a/b","small_model":"c/d","lsp":true,"agent":{"inspector":{"model":"e/f"}}}"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let put_back = opencode_put_back_by_undo(
            &artifact,
            Some("artifacts/opencode-config"),
            &backups,
            &base,
            &home,
        );
        // The main models too: a write can take them out since a cleared override does.
        assert_eq!(
            put_back,
            [
                "agent",
                "agent.inspector",
                "agent.inspector.model",
                "lsp",
                "model",
                "small_model"
            ]
        );
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_path_taken_out_of_the_file_keeps_its_earlier_value() {
        use serde_json::json;
        let user = config_paths(json!({"agent": {"inspector": {"model": "mine/pin"}}}));
        let pinned = config_paths(json!({"agent": {"inspector": {"model": "strong/critic"}}}));
        let mut record = after_write(None, &user, &pinned, "1");
        assert_eq!(
            record.replaced["agent.inspector.model"],
            earlier(json!("mine/pin"), "1")
        );
        // The override is cleared and the merge takes the app's model out again.
        end_changed_paths(&mut record, &config_paths(json!({})));
        assert!(record.owned.is_empty(), "{:?}", record.owned);
        assert_eq!(
            record.replaced["agent.inspector.model"],
            earlier(json!("mine/pin"), "1")
        );
        // A value the user writes there later is theirs: the entry goes.
        end_changed_paths(
            &mut record,
            &config_paths(json!({"agent": {"inspector": {"model": "mine/new"}}})),
        );
        assert!(record.replaced.is_empty());
    }

    #[test]
    fn a_write_the_record_pass_cannot_read_leaves_a_record_that_knows_nothing_per_path() {
        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        let base = temp_dir("unread-write");
        let home = base.join("home");
        let ws = base.join("ws");
        fs::create_dir_all(&ws).unwrap();
        crate::test_env::set_test_user_dirs(&home);
        let bundled = crate::setup_roots::bundled_root().unwrap();
        let artifact = ArtifactId::OpenCodeConfig;
        let dest = artifact.resolve_dest(&home, &ws).unwrap();
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        // What the write left cannot be read strictly (no apply writes this; a seam for the rule).
        fs::write(&dest, "{\n  // DUMMY-COMMENT\n  \"share\": \"auto\"\n}\n").unwrap();
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let previous = ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: digest("bundle"),
            artifacts: vec![ManagedArtifactRecord {
                identity: artifact_identity(&artifact),
                hash: digest("projection"),
                surface: Some("open_code_config".into()),
                role_models: Default::default(),
                owned_values: Some([("share".to_string(), digest("app"))].into()),
                replaced: [(
                    "share".to_string(),
                    ReplacedValue {
                        digest: digest("earlier"),
                        transaction: "0".into(),
                    },
                )]
                .into(),
                origin_unknown: Default::default(),
                after_removal: false,
            }],
        };
        let operation = crate::setup_transaction::ArtifactManifestOperation {
            artifact: artifact.clone(),
            surface: SetupSurfaceId::OpenCodeConfig,
            kind: crate::setup_lifecycle::OperationKind::Update,
            post_apply_digest: Some(digest("written")),
            ..Default::default()
        };
        let next = next_state_from_operations(
            Some(&previous),
            &bundled,
            &ws,
            &home,
            Some(Transaction {
                id: "1",
                backup_dir: &base,
            }),
            &[operation],
            &[],
        )
        .unwrap();
        let record = next
            .artifacts
            .iter()
            .find(|record| record.identity == artifact_identity(&artifact))
            .unwrap();
        assert_eq!(record.owned_values, None);
        assert!(record.replaced.is_empty() && record.origin_unknown.is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_backup_path_outside_the_transaction_folder_is_never_read() {
        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        let base = temp_dir("outside-backup");
        let home = base.join("home");
        let ws = base.join("ws");
        let backups = base.join("backups");
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(&backups).unwrap();
        crate::test_env::set_test_user_dirs(&home);
        let bundled = crate::setup_roots::bundled_root().unwrap();
        let artifact = ArtifactId::OpenCodeConfig;
        let dest = artifact.resolve_dest(&home, &ws).unwrap();
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(&dest, r#"{"share":"disabled"}"#).unwrap();
        // A file of the user's outside the transaction folder, named by an absolute path.
        let outside = base.join("elsewhere.json");
        fs::write(&outside, r#"{"share":"manual","lsp":true}"#).unwrap();
        let rel = outside.to_string_lossy().into_owned();
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let previous = ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: digest("bundle"),
            artifacts: vec![ManagedArtifactRecord {
                identity: artifact_identity(&artifact),
                hash: digest("projection"),
                surface: Some("open_code_config".into()),
                role_models: Default::default(),
                owned_values: Some(Default::default()),
                replaced: Default::default(),
                origin_unknown: Default::default(),
                after_removal: false,
            }],
        };
        let operation = crate::setup_transaction::ArtifactManifestOperation {
            artifact: artifact.clone(),
            surface: SetupSurfaceId::OpenCodeConfig,
            kind: crate::setup_lifecycle::OperationKind::Update,
            backup_rel: Some(rel.clone()),
            post_apply_digest: Some(digest("written")),
            ..Default::default()
        };
        let next = next_state_from_operations(
            Some(&previous),
            &bundled,
            &ws,
            &home,
            Some(Transaction {
                id: "1",
                backup_dir: &backups,
            }),
            &[operation],
            &[],
        )
        .unwrap();
        let record = next
            .artifacts
            .iter()
            .find(|record| record.identity == artifact_identity(&artifact))
            .unwrap();
        assert_eq!(record.owned_values, None, "{record:?}");
        assert!(record.replaced.is_empty());
        assert!(opencode_put_back_by_undo(&artifact, Some(&rel), &backups, &ws, &home).is_empty());
        let _ = fs::remove_dir_all(base);
    }

    #[test]
    fn a_backup_path_is_accepted_only_as_plain_names() {
        assert!(is_plain_relative("artifacts/opencode-config"));
        for rel in ["", "..", "artifacts/../x", "./artifacts", "/etc/passwd"] {
            assert!(!is_plain_relative(rel), "{rel}");
        }
        #[cfg(windows)]
        for rel in [r"C:x", r"C:\x", r"\\server\share\x", r"\x"] {
            assert!(!is_plain_relative(rel), "{rel}");
        }
    }

    use crate::setup_lifecycle::OperationKind as Kind;
    use crate::setup_transaction::{ApplyStatus as Apply, RollbackStatus as Rollback};

    /// Every variant; a new one fails to compile here until it is listed.
    fn every_apply_status() -> [Apply; 4] {
        let all = [
            Apply::Pending,
            Apply::InFlight,
            Apply::Applied,
            Apply::Failed,
        ];
        for status in all {
            match status {
                Apply::Pending | Apply::InFlight | Apply::Applied | Apply::Failed => {}
            }
        }
        all
    }

    fn every_rollback_status() -> [Rollback; 4] {
        let all = [
            Rollback::Pending,
            Rollback::InFlight,
            Rollback::Restored,
            Rollback::Failed,
        ];
        for status in all {
            match status {
                Rollback::Pending | Rollback::InFlight | Rollback::Restored | Rollback::Failed => {}
            }
        }
        all
    }

    fn every_kind() -> [Kind; 7] {
        let all = [
            Kind::NoChange,
            Kind::Create,
            Kind::Update,
            Kind::Conflict,
            Kind::Manual,
            Kind::Unavailable,
            Kind::Remove,
        ];
        for kind in all {
            match kind {
                Kind::NoChange
                | Kind::Create
                | Kind::Update
                | Kind::Conflict
                | Kind::Manual
                | Kind::Unavailable
                | Kind::Remove => {}
            }
        }
        all
    }

    #[test]
    fn a_rollback_strips_the_per_path_fields_of_every_write_it_did_not_restore() {
        // For `Create` and `Update`: apply status, rollback status, strip.
        let table = [
            (Apply::Pending, Rollback::Pending, false),
            (Apply::Pending, Rollback::InFlight, false),
            (Apply::Pending, Rollback::Restored, false),
            (Apply::Pending, Rollback::Failed, false),
            (Apply::InFlight, Rollback::Pending, true),
            (Apply::InFlight, Rollback::InFlight, true),
            (Apply::InFlight, Rollback::Restored, false),
            (Apply::InFlight, Rollback::Failed, true),
            (Apply::Applied, Rollback::Pending, true),
            (Apply::Applied, Rollback::InFlight, true),
            (Apply::Applied, Rollback::Restored, false),
            (Apply::Applied, Rollback::Failed, true),
            (Apply::Failed, Rollback::Pending, true),
            (Apply::Failed, Rollback::InFlight, true),
            (Apply::Failed, Rollback::Restored, false),
            (Apply::Failed, Rollback::Failed, true),
        ];
        assert_eq!(
            table.len(),
            every_apply_status().len() * every_rollback_status().len()
        );
        for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
            for kind in every_kind() {
                for apply in every_apply_status() {
                    for rollback in every_rollback_status() {
                        let listed = table
                            .iter()
                            .find(|(a, r, _)| *a == apply && *r == rollback)
                            .map(|(_, _, strip)| *strip)
                            .expect("every pair is listed");
                        let expected = matches!(kind, Kind::Create | Kind::Update) && listed;
                        assert_eq!(
                            strips_after_rollback(&artifact, kind, apply, rollback),
                            expected,
                            "{artifact:?} {kind:?} {apply:?} {rollback:?}"
                        );
                    }
                }
            }
        }
        // Every other artifact keeps the rules it has.
        assert!(!strips_after_rollback(
            &ArtifactId::ClaudeSettings,
            Kind::Update,
            Apply::Applied,
            Rollback::Failed
        ));
    }

    #[test]
    fn an_undo_keeps_per_path_fields_only_where_the_current_record_has_them() {
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let record = |artifact: &ArtifactId, owned: Option<&str>| ManagedArtifactRecord {
            identity: artifact_identity(artifact),
            hash: digest("projection"),
            surface: Some("open_code_config".into()),
            role_models: Default::default(),
            owned_values: owned.map(|path| [(path.to_string(), digest(path))].into()),
            replaced: Default::default(),
            origin_unknown: Default::default(),
            after_removal: false,
        };
        let state = |artifacts: Vec<ManagedArtifactRecord>| ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: digest("bundle"),
            artifacts,
        };
        let config = ArtifactId::OpenCodeConfig;
        let tui = ArtifactId::OpenCodeTui;
        // With fields: round 1's rule. Older form, or no record: nothing to keep.
        let current = state(vec![record(&config, Some("share")), record(&tui, None)]);
        assert_eq!(
            unknown_to_current(Some(&current)),
            [artifact_identity(&tui)].into()
        );
        let current = state(vec![record(&tui, Some("theme"))]);
        assert_eq!(
            unknown_to_current(Some(&current)),
            [artifact_identity(&config)].into()
        );
        // An unreadable current state decides nothing here.
        assert!(unknown_to_current(None).is_empty());
    }

    #[test]
    fn the_file_pass_after_an_undo_leaves_a_record_without_per_path_fields_alone() {
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let state = ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: digest("bundle"),
            artifacts: vec![ManagedArtifactRecord {
                identity: artifact_identity(&ArtifactId::OpenCodeConfig),
                hash: digest("projection"),
                surface: Some("open_code_config".into()),
                role_models: Default::default(),
                owned_values: None,
                replaced: Default::default(),
                origin_unknown: Default::default(),
                after_removal: false,
            }],
        };
        let raw = serde_json::to_vec_pretty(&state).unwrap();
        let base = temp_dir("older-file-pass");
        // No file at all: a record that listed paths would lose them; this one has none.
        assert_eq!(
            end_opencode_ownership_the_files_lack(&raw, &base, &base.join("home")),
            None
        );
    }

    #[test]
    fn the_mark_of_a_removal_is_additive_and_the_2026_11_14_reader_drops_it() {
        #[derive(Serialize, Deserialize)]
        struct Record2026_11_14 {
            identity: String,
            hash: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            surface: Option<String>,
            #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
            role_models: BTreeMap<String, String>,
        }
        let record = ManagedArtifactRecord {
            identity: artifact_identity(&ArtifactId::OpenCodeConfig),
            hash: crate::stable_digest::bytes(b"projection"),
            surface: Some("open_code_config".into()),
            role_models: Default::default(),
            owned_values: Some(Default::default()),
            replaced: Default::default(),
            origin_unknown: Default::default(),
            after_removal: true,
        };
        let written = serde_json::to_value(&record).unwrap();
        assert_eq!(written["after_removal"], serde_json::json!(true));
        let older: Record2026_11_14 = serde_json::from_value(written).expect("older reader");
        let rewritten: ManagedArtifactRecord =
            serde_json::from_value(serde_json::to_value(&older).unwrap()).unwrap();
        assert!(!rewritten.after_removal);
        // Without the mark nothing is written: a record reads as before.
        assert!(serde_json::to_value(&rewritten)
            .unwrap()
            .get("after_removal")
            .is_none());
    }

    #[test]
    fn a_strip_keeps_the_mark_of_a_removal() {
        let identity = artifact_identity(&ArtifactId::OpenCodeConfig);
        let state = serde_json::json!({
            "schema_version": MANAGED_STATE_SCHEMA_VERSION,
            "bundled_version": crate::stable_digest::bytes(b"bundle"),
            "artifacts": [{
                "identity": identity,
                "hash": crate::stable_digest::bytes(b"projection"),
                "owned_values": {},
                "after_removal": true,
            }],
        });
        let raw = serde_json::to_vec(&state).unwrap();
        let stripped = strip_opencode_values(&raw, &[identity.clone()].into()).expect("strip");
        let state: ManagedState = serde_json::from_slice(&stripped).unwrap();
        assert_eq!(state.artifacts[0].owned_values, None);
        assert!(state.artifacts[0].after_removal);
    }

    #[test]
    fn replaced_values_are_additive_and_the_2026_11_14_reader_loses_only_the_new_fields() {
        // The record as 2026.11.14 reads and writes it.
        #[derive(Serialize, Deserialize)]
        struct Record2026_11_14 {
            identity: String,
            hash: String,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            surface: Option<String>,
            #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
            role_models: BTreeMap<String, String>,
        }
        let digest = |value: &str| crate::stable_digest::bytes(value.as_bytes());
        let record = ManagedArtifactRecord {
            identity: artifact_identity(&ArtifactId::OpenCodeConfig),
            hash: digest("projection"),
            surface: Some("open_code_config".into()),
            role_models: [("inspector".to_string(), "strong/critic".to_string())].into(),
            owned_values: Some(
                [
                    ("share".to_string(), digest("\"disabled\"")),
                    ("permission".to_string(), digest("{}")),
                ]
                .into(),
            ),
            replaced: [(
                "share".to_string(),
                ReplacedValue {
                    digest: digest("\"manual\""),
                    transaction: "1764400000000000000".to_string(),
                },
            )]
            .into(),
            origin_unknown: ["permission".to_string()].into(),
            after_removal: false,
        };
        let written = serde_json::to_value(&record).unwrap();
        assert_eq!(
            written["replaced"]["share"],
            serde_json::json!({
                "digest": digest("\"manual\""),
                "transaction": "1764400000000000000",
            })
        );
        assert_eq!(written["origin_unknown"], serde_json::json!(["permission"]));

        let older: Record2026_11_14 = serde_json::from_value(written).expect("older reader");
        let rewritten: ManagedArtifactRecord =
            serde_json::from_value(serde_json::to_value(&older).unwrap()).unwrap();
        assert_eq!(
            rewritten,
            ManagedArtifactRecord {
                owned_values: None,
                replaced: BTreeMap::new(),
                origin_unknown: BTreeSet::new(),
                after_removal: false,
                ..record
            }
        );
        // Empty fields are not written: a record without them reads as before.
        let shown = serde_json::to_value(&rewritten).unwrap();
        assert!(shown.get("replaced").is_none(), "{shown}");
        assert!(shown.get("origin_unknown").is_none(), "{shown}");
    }

    #[test]
    fn schema_one_is_not_trusted() {
        let root = temp_dir("schema-one");
        fs::create_dir_all(root.join(crate::workspace_layout::STATE_DIR)).unwrap();
        fs::write(
            managed_state_path(&root),
            r#"{"schema_version":1,"bundled_version":"legacy","artifacts":[]}"#,
        )
        .unwrap();
        assert!(read_managed_state(&root).is_none());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn managed_state_symlink_is_not_trusted_or_overwritten() {
        let root = temp_dir("symlink");
        fs::create_dir_all(root.join(crate::workspace_layout::STATE_DIR)).unwrap();
        let outside = root.join("outside.json");
        fs::write(&outside, "{}").unwrap();
        std::os::unix::fs::symlink(&outside, managed_state_path(&root)).unwrap();
        assert!(read_managed_state(&root).is_none());
        let state = ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: crate::stable_digest::bytes(b"bundle"),
            artifacts: vec![],
        };
        assert!(write_managed_state_atomic(&root, &state)
            .unwrap_err()
            .contains("symlink"));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn stale_record_follows_installed_content_that_matches_source() {
        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        let base = temp_dir("stale-record");
        let home = base.join("home");
        let ws = base.join("ws");
        fs::create_dir_all(home.join(".codex")).unwrap();
        fs::create_dir_all(home.join(".config/opencode")).unwrap();
        crate::test_env::set_test_user_dirs(&home);
        let bundled = crate::setup_roots::bundled_root().unwrap();

        // Codex rules were synced by other means: installed == current source,
        // but the record still holds an older hash.
        let source = fs::read(bundled.join("templates/sync/codex-rules.md")).unwrap();
        fs::write(home.join(".codex/AGENTS.md"), &source).unwrap();
        // OpenCode rules were edited by the user: differs from record and source.
        fs::write(home.join(".config/opencode/AGENTS.md"), "user edit").unwrap();
        let stale_hash = crate::stable_digest::bytes(b"older shipped version");
        let record = |artifact: &ArtifactId| ManagedArtifactRecord {
            identity: artifact_identity(artifact),
            hash: stale_hash.clone(),
            surface: None,
            role_models: Default::default(),
            replaced: Default::default(),
            origin_unknown: Default::default(),
            after_removal: false,
            owned_values: None,
        };
        let previous = ManagedState {
            schema_version: MANAGED_STATE_SCHEMA_VERSION,
            bundled_version: crate::stable_digest::bytes(b"bundle"),
            artifacts: vec![
                record(&ArtifactId::CodexRules),
                record(&ArtifactId::OpenCodeRules),
            ],
        };

        let next =
            next_state_from_operations(Some(&previous), &bundled, &ws, &home, None, &[], &[])
                .expect("next state");

        let hash_of = |artifact: &ArtifactId| {
            next.artifacts
                .iter()
                .find(|r| r.identity == artifact_identity(artifact))
                .map(|r| r.hash.clone())
                .expect("record kept")
        };
        assert_eq!(
            hash_of(&ArtifactId::CodexRules),
            crate::stable_digest::bytes(&source),
            "record must follow installed content that equals the source"
        );
        assert_eq!(
            hash_of(&ArtifactId::OpenCodeRules),
            stale_hash,
            "user-modified artifact keeps its record"
        );
        let _ = fs::remove_dir_all(base);
    }
}
