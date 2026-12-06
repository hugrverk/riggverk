//! Taking the app's values out of `opencode.json` and `tui.json`, or putting the user's earlier
//! values back: the backup that holds an earlier value, what becomes of each path the record lists,
//! and the bytes to write. Wired into the planner, the apply and the undo from slice 6a-2 on.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{is_plain_relative, opencode_file_paths, EarlierValues};
use crate::artifact_registry::ArtifactId;

#[cfg(test)]
thread_local! {
    /// How many backup lookups this thread made: the tests count the reads a plan makes.
    pub(crate) static BACKUP_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The most a transaction manifest is read with, far above what its operations can hold.
pub(crate) const MAX_MANIFEST_BYTES: u64 = 16 * 1024 * 1024;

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
pub(crate) fn transaction_backup_object(
    workspace_root: &Path,
    _home: &Path,
    artifact: &ArtifactId,
    transaction: &str,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    use crate::setup_transaction as transactions;
    #[cfg(test)]
    BACKUP_LOOKUPS.with(|count| count.set(count.get() + 1));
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
    // Read loosely: a status, a field or an operation of an artifact this version does not know
    // must not hide this one.
    let manifest: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&manifest).ok()?).ok()?;
    let recorded = manifest.get("workspace_key")?.as_str()?;
    let current = transactions::workspace_key(workspace_root).ok()?;
    if !transactions::workspace_keys_match(recorded, &current) {
        return None;
    }
    let wanted = serde_json::to_value(artifact).ok()?;
    let mut operations = manifest
        .get("operations")?
        .as_array()?
        .iter()
        .filter(|operation| operation.get("artifact") == Some(&wanted));
    // The app writes one operation per artifact; with two, neither is known to be the backup.
    let (Some(operation), None) = (operations.next(), operations.next()) else {
        return None;
    };
    let rel = operation.get("backup_rel")?.as_str()?;
    if !is_plain_relative(rel) {
        return None;
    }
    let backup = folder.join(rel);
    transactions::reject_symlink_parent_chain(&backup, &folder, "setup backup").ok()?;
    transactions::check_backup_trusted(&backup, &folder).ok()?;
    crate::light_mcp::read_object(&backup).ok()?
}

/// What taking the app's values out of `opencode.json` or `tui.json` plans to. The planned content
/// is file text (an earlier value put back can hold a token): the type has neither `Debug` nor
/// `Serialize`.
pub(crate) enum RemovalPlan {
    /// Nothing to write. The file is not opened when the record may own nothing removable.
    Nothing,
    /// The file is one the app does not edit (linked, not strict JSON, not an object), while the
    /// record may own something removable there: never rewritten.
    Refused(crate::light_mcp::Refusal),
    /// Write `content` over the file whose whole-file digest is `expected_installed_digest`.
    Write {
        content: String,
        expected_installed_digest: String,
        leaves: crate::claude_settings::Leaves,
    },
}

/// The removal of the app's values from the file of `artifact` (`opencode.json` or `tui.json`)
/// under `record`, from one strict read of the file: its bytes give the digest the write is
/// checked against, its parse what is taken out (see [`opencode_removal`]). A record that lists
/// no path, and one without per-path fields for `tui.json`, plan nothing without opening the
/// file. A backup is read once per transaction, and only for an earlier value that can be put
/// back: owned, in the file with the owned digest, not of unknown origin.
pub(crate) fn plan_removal(
    artifact: &ArtifactId,
    workspace_root: &Path,
    home: &Path,
    record: &super::ManagedArtifactRecord,
) -> RemovalPlan {
    let known = EarlierValues::of(record);
    let may_own = match &known {
        Some(known) => known.lists_a_path(),
        None => *artifact == ArtifactId::OpenCodeConfig,
    };
    let Ok(dest) = artifact.resolve_dest(home, workspace_root) else {
        return RemovalPlan::Nothing;
    };
    if !may_own {
        return RemovalPlan::Nothing;
    }
    let (bytes, installed) = match crate::light_mcp::read_object_with_bytes(&dest) {
        Ok(Some(read)) => read,
        Ok(None) => return RemovalPlan::Nothing,
        Err(refusal) => return RemovalPlan::Refused(refusal),
    };
    let removal = match &known {
        Some(known) => {
            let backups = restorable_backups(artifact, workspace_root, home, known, &installed);
            opencode_removal(artifact, &installed, RecordKnows::PerPath(known), &backups)
        }
        None => opencode_removal(
            artifact,
            &installed,
            RecordKnows::Older {
                playwright_is_apps: older_playwright_is_apps(
                    workspace_root,
                    home,
                    record,
                    &installed,
                ),
            },
            &BTreeMap::new(),
        ),
    };
    if !removal.changes_values() {
        return RemovalPlan::Nothing;
    }
    let content = match artifact {
        ArtifactId::OpenCodeConfig => std::str::from_utf8(&bytes)
            .map_err(|_| String::new())
            .and_then(|text| render_opencode_config_removal(text, &removal.config)),
        _ => render_opencode_tui_removal(removal.config),
    };
    match content {
        Ok(content) => RemovalPlan::Write {
            content,
            expected_installed_digest: crate::stable_digest::bytes(&bytes),
            leaves: removal.leaves,
        },
        Err(_) => RemovalPlan::Nothing,
    }
}

/// The backups the earlier values of `known` that could be put back are read from, by
/// transaction: one lookup per transaction, none for an entry the removal would leave anyway.
fn restorable_backups(
    artifact: &ArtifactId,
    workspace_root: &Path,
    home: &Path,
    known: &EarlierValues,
    installed: &serde_json::Map<String, serde_json::Value>,
) -> BTreeMap<String, serde_json::Map<String, serde_json::Value>> {
    let file = opencode_file_paths(artifact, installed);
    let transactions: std::collections::BTreeSet<&str> = known
        .owned
        .iter()
        .filter(|(path, owned)| {
            !file.objects.contains(*path)
                && file.values.get(*path) == Some(*owned)
                && !known.origin_unknown.contains(*path)
        })
        .filter_map(|(path, _)| known.replaced.get(path))
        .map(|entry| entry.transaction.as_str())
        .collect();
    transactions
        .into_iter()
        .filter_map(|id| {
            transaction_backup_object(workspace_root, home, artifact, id)
                .map(|backup| (id.to_string(), backup))
        })
        .collect()
}

/// Whether the Playwright entry `installed` holds is the app's under a record without per-path
/// fields: the planner's gate holds for the record (its `hash` is the file's managed projection,
/// or [`crate::setup_fingerprint::opencode_record_holds`]), or the entry is the one this version
/// renders. Decided from the installed file, never from the record alone. The `hash` proof is
/// not part of the gate's second test: it leaves out a `model` or `small_model` the render lacks,
/// which `opencode_record_holds` counts.
fn older_playwright_is_apps(
    workspace_root: &Path,
    home: &Path,
    record: &super::ManagedArtifactRecord,
    installed: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    let Some(entry) = installed.get("mcp").and_then(|mcp| mcp.get("playwright")) else {
        return false;
    };
    record_gate_holds(workspace_root, home, record)
        || rendered_playwright_entry(workspace_root, home).is_some_and(|rendered| {
            let digest = crate::claude_settings::value_digest(entry);
            crate::claude_settings::value_digest(&rendered) == digest
                || ArtifactId::OpenCodePlaywrightMcp
                    .resolve_dest(home, workspace_root)
                    .ok()
                    .and_then(|file| with_the_earlier_config_pair(&rendered, &file))
                    .is_some_and(|earlier| crate::claude_settings::value_digest(&earlier) == digest)
        })
}

/// `rendered` as 2026.12.1 and earlier wrote the entry: with `--config <file>` after the package,
/// where `<file>` is the Playwright config file those versions installed. `None` when the entry
/// has no package word to place the pair after.
fn with_the_earlier_config_pair(
    rendered: &serde_json::Value,
    file: &Path,
) -> Option<serde_json::Value> {
    let mut earlier = rendered.clone();
    let command = earlier.get_mut("command")?.as_array_mut()?;
    let package = command.iter().position(|word| {
        word.as_str()
            .is_some_and(|word| word.starts_with("@playwright/mcp@"))
    })?;
    command.splice(
        package + 1..package + 1,
        [
            serde_json::Value::from("--config"),
            serde_json::Value::from(file.to_string_lossy().into_owned()),
        ],
    );
    Some(earlier)
}

/// Whether the planner's gate holds for `record`, the record of `opencode.json`: its `hash` is the
/// managed projection of the installed file, or [`crate::setup_fingerprint::opencode_record_holds`].
fn record_gate_holds(
    workspace_root: &Path,
    home: &Path,
    record: &super::ManagedArtifactRecord,
) -> bool {
    crate::setup_fingerprint::artifact_installed_managed_digest(
        &ArtifactId::OpenCodeConfig,
        workspace_root,
        home,
    )
    .is_ok_and(|digest| digest == record.hash)
        || crate::setup_fingerprint::opencode_record_holds(workspace_root, home, &record.hash)
}

/// The Playwright entry of `opencode.json` as this version renders it for `home`.
fn rendered_playwright_entry(workspace_root: &Path, home: &Path) -> Option<serde_json::Value> {
    let template = crate::setup_roots::bundled_root_for(workspace_root)
        .ok()?
        .join("templates/opencode.json");
    let template: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(template).ok()?).ok()?;
    let rendered = crate::commands::render_expected_opencode_config(&template, home)?;
    rendered.get("mcp")?.get("playwright").cloned()
}

/// What a regular write of `opencode.json` does with the models the app wrote there that no
/// override sets any more: a main model it takes out, and a main or role model it puts the user's
/// earlier value back for. The values are file content, read from a backup: kept in memory, never
/// printed or serialized, so the type has neither `Debug` nor `Serialize`.
#[derive(Default)]
pub(crate) struct StaleModels {
    /// `model` and `small_model`, when the app's value goes and nothing comes back.
    pub(crate) removed: Vec<String>,
    /// The path (`model`, `small_model`, `agent.<role>.model`) and the earlier value put back.
    pub(crate) restored: BTreeMap<String, serde_json::Value>,
}

impl StaleModels {
    pub(crate) fn is_empty(&self) -> bool {
        self.removed.is_empty() && self.restored.is_empty()
    }

    /// The paths, as the plan and the manifest of the write keep them.
    pub(crate) fn leaves(&self) -> Option<crate::claude_settings::Leaves> {
        (!self.is_empty()).then(|| crate::claude_settings::Leaves {
            removed: self.removed.clone(),
            restored: self.restored.keys().cloned().collect(),
            of_write: true,
            ..Default::default()
        })
    }
}

/// The stale models of `installed`, the `opencode.json` an install is about to merge `rendered`
/// into (see [`StaleModels`]). A model path `rendered` does not set, which the record on disk owns
/// with the digest the file holds, gets the outcome [`opencode_removal`] gives every value: an
/// earlier value the backup proves comes back; a model of unknown origin, and one whose earlier
/// value cannot be proven, stay; any other main model goes. A role model that only goes is not
/// listed: the merge takes out every role model the app wrote, as before. Nothing without a record
/// with per-path fields, and nothing after a removal of the app's values: the next write is then
/// planned as a first install. Nothing either while the planner's gate does not hold for the
/// record (the user changed a managed key since the app wrote the file): a stale model alone
/// never turns a file that was current into a conflict. A backup is read once per transaction,
/// and only for an entry that could be put back.
pub(crate) fn stale_models(
    workspace_root: Option<&Path>,
    home: &Path,
    installed: &serde_json::Value,
    rendered: &serde_json::Value,
) -> StaleModels {
    let artifact = ArtifactId::OpenCodeConfig;
    let identity = super::artifact_identity(&artifact);
    let record = workspace_root
        .and_then(super::read_managed_state)
        .and_then(|state| {
            state
                .artifacts
                .into_iter()
                .find(|record| record.identity == identity)
        })
        .filter(|record| !record.after_removal);
    let (Some(workspace_root), Some(installed), Some(mut known)) = (
        workspace_root,
        installed.as_object(),
        record.as_ref().and_then(EarlierValues::of),
    ) else {
        return StaleModels::default();
    };
    let stale = crate::commands::model_paths_not_set(rendered);
    known.owned.retain(|path, _| stale.contains(path));
    known
        .replaced
        .retain(|path, _| known.owned.contains_key(path));
    known
        .origin_unknown
        .retain(|path| known.owned.contains_key(path));
    if known.owned.is_empty()
        || !record
            .as_ref()
            .is_some_and(|record| record_gate_holds(workspace_root, home, record))
    {
        return StaleModels::default();
    }
    let backups = restorable_backups(&artifact, workspace_root, home, &known, installed);
    let removal = opencode_removal(&artifact, installed, RecordKnows::PerPath(&known), &backups);
    let restored = removal
        .leaves
        .restored
        .iter()
        .filter_map(|path| {
            managed_value_at(&artifact, &removal.config, path)
                .map(|value| (path.clone(), value.clone()))
        })
        .collect();
    StaleModels {
        removed: removal
            .leaves
            .removed
            .into_iter()
            .filter(|path| crate::commands::is_main_model(path))
            .collect(),
        restored,
    }
}

/// What a record of `opencode.json` or `tui.json` knows when the app takes its values out.
pub(crate) enum RecordKnows<'a> {
    /// The per-path fields of a record of this version.
    PerPath(&'a EarlierValues),
    /// A record without them (one of an older version): only whether the Playwright entry the
    /// file holds is proven the app's.
    Older { playwright_is_apps: bool },
}

/// What becomes of one managed value path the record lists when the app takes its values out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PathOutcome {
    /// The app's value goes.
    Removed,
    /// The user's earlier value, read from a transaction backup, goes in place of the app's.
    Restored,
    /// The file holds another value than the app wrote: the user's now.
    LeftChanged,
    /// Whose the value before the app's was is not known.
    LeftUnknown,
    /// The app went over an earlier value that can no longer be read as it was.
    LeftUnproven,
    /// An agent's permission block of the app's (`agent.plan.permission`), kept because the global
    /// `permission` block it closes stays in the file.
    LeftWithGlobal,
}

/// A file of `opencode.json` or `tui.json` with the app's values taken out. `config` is file
/// content: kept in memory, never printed or serialized, so the type has neither `Debug` nor
/// `Serialize`.
pub(crate) struct Removal {
    pub(crate) config: serde_json::Map<String, serde_json::Value>,
    /// One outcome per managed value path the record lists and the file holds.
    #[allow(dead_code)]
    // The review, the record and the undo use the leaves; the tests read this.
    pub(crate) outcomes: BTreeMap<String, PathOutcome>,
    /// The paths removed and restored, as the manifest keeps them for the undo, and the permission
    /// blocks left with the global one, for the review.
    pub(crate) leaves: crate::claude_settings::Leaves,
}

impl Removal {
    /// Whether a value was removed or restored: only then is the file to be written. Dropping an
    /// empty object alone is no change.
    pub(crate) fn changes_values(&self) -> bool {
        !self.leaves.removed.is_empty() || !self.leaves.restored.is_empty()
    }
}

/// `installed`, a file of `artifact` (`opencode.json` or `tui.json`), with the values the record
/// says are the app's taken out. Pure: no file is read. For each managed value path the record
/// owns, the first that holds of: absent from the file: nothing; another digest than the owned
/// one: left changed; of unknown origin: left; an earlier value that the backup of its transaction
/// (in `backups`, by transaction id) holds with the recorded digest: restored in place; another
/// earlier value: left unproven; else removed. `model`, `small_model` and the role models follow
/// the same rule as every other value. An agent's permission block that would go or be restored
/// stays instead while the global `permission` block stays (one the removal neither takes out nor
/// restores, the app's or not): it closes what that block opens for OpenCode's read-only agents.
/// Then each object the record owns (the app created it) goes
/// once it is empty, deepest first; one the user created stays, also when empty. A record of an
/// older version takes out only a Playwright entry proven the app's, and drops no object. A path
/// that is not a managed path of `artifact` is never touched, whatever the record lists.
pub(crate) fn opencode_removal(
    artifact: &ArtifactId,
    installed: &serde_json::Map<String, serde_json::Value>,
    known: RecordKnows<'_>,
    backups: &BTreeMap<String, serde_json::Map<String, serde_json::Value>>,
) -> Removal {
    let mut config = installed.clone();
    let mut outcomes = BTreeMap::new();
    let file = opencode_file_paths(artifact, installed);
    match known {
        RecordKnows::Older { playwright_is_apps } => {
            const PLAYWRIGHT: &str = "mcp.playwright";
            if *artifact == ArtifactId::OpenCodeConfig
                && playwright_is_apps
                && file.values.contains_key(PLAYWRIGHT)
            {
                take_out(artifact, &mut config, PLAYWRIGHT);
                outcomes.insert(PLAYWRIGHT.to_string(), PathOutcome::Removed);
            }
        }
        RecordKnows::PerPath(known) => {
            // Every outcome is decided before the file changes: an agent's block depends on the
            // global `permission` block, which sorts after it.
            let mut earlier_values = BTreeMap::new();
            for (path, owned) in &known.owned {
                // An object path is never a value: it goes below, or not at all.
                if file.objects.contains(path) {
                    continue;
                }
                let outcome = match file.values.get(path) {
                    None => continue,
                    Some(digest) if digest != owned => PathOutcome::LeftChanged,
                    Some(_) if known.origin_unknown.contains(path) => PathOutcome::LeftUnknown,
                    Some(_) => match known.replaced.get(path) {
                        None => PathOutcome::Removed,
                        Some(entry) => {
                            let earlier = backups.get(&entry.transaction).and_then(|backup| {
                                managed_value_at(artifact, backup, path).filter(|value| {
                                    crate::claude_settings::value_digest(value) == entry.digest
                                })
                            });
                            match earlier {
                                // The file holds that value already: nothing to put back.
                                Some(value)
                                    if crate::claude_settings::value_digest(value) == *owned =>
                                {
                                    continue
                                }
                                Some(value) => {
                                    earlier_values.insert(path.clone(), value.clone());
                                    PathOutcome::Restored
                                }
                                None => PathOutcome::LeftUnproven,
                            }
                        }
                    },
                };
                outcomes.insert(path.clone(), outcome);
            }
            // The agents' blocks close what the global block opens for OpenCode's read-only
            // agents, so they stay while a global block stays that is not the user's earlier one.
            let global_stays = global_permission_stays(artifact, &file, &outcomes);
            for (path, outcome) in &mut outcomes {
                if global_stays
                    && is_agent_permission(path)
                    && matches!(outcome, PathOutcome::Removed | PathOutcome::Restored)
                {
                    *outcome = PathOutcome::LeftWithGlobal;
                }
                match outcome {
                    PathOutcome::Removed => take_out(artifact, &mut config, path),
                    PathOutcome::Restored => {
                        if let Some(value) = earlier_values.remove(path) {
                            put_in_place(artifact, &mut config, path, value);
                        }
                    }
                    _ => {}
                }
            }
            let mut created: Vec<&String> = known
                .owned
                .iter()
                .filter(|(path, digest)| {
                    file.objects.contains(*path) && **digest == super::created_object_digest()
                })
                .map(|(path, _)| path)
                .collect();
            created.sort_by_key(|path| std::cmp::Reverse(path.matches('.').count()));
            for path in created {
                if object_at(&config, path).is_some_and(serde_json::Map::is_empty) {
                    take_out(artifact, &mut config, path);
                }
            }
        }
    }
    let with = |wanted: PathOutcome| {
        outcomes
            .iter()
            .filter(|(_, outcome)| **outcome == wanted)
            .map(|(path, _)| path.clone())
            .collect()
    };
    // The global block is named with the agents' blocks it keeps, for the review.
    let mut left_rules: Vec<String> = with(PathOutcome::LeftWithGlobal);
    if !left_rules.is_empty() {
        left_rules.insert(0, GLOBAL_PERMISSION.to_string());
    }
    let leaves = crate::claude_settings::Leaves {
        removed: with(PathOutcome::Removed),
        restored: with(PathOutcome::Restored),
        left_rules,
        ..Default::default()
    };
    Removal {
        config,
        outcomes,
        leaves,
    }
}

/// The global permission block of `opencode.json`.
const GLOBAL_PERMISSION: &str = "permission";

/// Whether `path` is the managed permission block of an agent (`agent.plan.permission`).
fn is_agent_permission(path: &str) -> bool {
    path.strip_prefix("agent.")
        .and_then(|rest| rest.strip_suffix(".permission"))
        .is_some_and(|name| !name.is_empty() && !name.contains('.'))
}

/// Whether the file of `artifact` keeps a global `permission` block after the removal: one it
/// holds that the removal neither takes out nor replaces with the user's earlier block. Its
/// outcome, if any, is in `outcomes`; a block the record does not own stays as well.
fn global_permission_stays(
    artifact: &ArtifactId,
    file: &super::Paths,
    outcomes: &BTreeMap<String, PathOutcome>,
) -> bool {
    *artifact == ArtifactId::OpenCodeConfig
        && file.values.contains_key(GLOBAL_PERMISSION)
        && !matches!(
            outcomes.get(GLOBAL_PERMISSION),
            Some(PathOutcome::Removed | PathOutcome::Restored)
        )
}

/// The value at the managed value path `path` of `config`, a file of `artifact`.
fn managed_value_at<'a>(
    artifact: &ArtifactId,
    config: &'a serde_json::Map<String, serde_json::Value>,
    path: &str,
) -> Option<&'a serde_json::Value> {
    if *artifact == ArtifactId::OpenCodeTui {
        let managed = crate::opencode_tui::managed_keys().ok()?;
        return managed
            .iter()
            .any(|key| key == path)
            .then(|| config.get(path))
            .flatten();
    }
    crate::commands::managed_opencode_paths(config)
        .into_iter()
        .find(|(managed, _)| managed == path)?
        .1
}

/// The object a dotted path (`agent.inspector`) of `config` names.
fn object_at<'a>(
    config: &'a serde_json::Map<String, serde_json::Value>,
    path: &str,
) -> Option<&'a serde_json::Map<String, serde_json::Value>> {
    path.split('.')
        .try_fold(config, |object, key| object.get(key)?.as_object())
}

/// The object that holds the last key of a path of a file of `artifact`, and that key. A path of
/// `opencode.json` is dotted (`agent.inspector.model`); a key of `tui.json` is a top-level key,
/// whatever it holds.
fn parent_of<'a, 'p>(
    artifact: &ArtifactId,
    config: &'a mut serde_json::Map<String, serde_json::Value>,
    path: &'p str,
) -> Option<(&'a mut serde_json::Map<String, serde_json::Value>, &'p str)> {
    let (parents, key) = match path.rsplit_once('.') {
        Some((parents, key)) if *artifact == ArtifactId::OpenCodeConfig => {
            (parents.split('.').collect(), key)
        }
        _ => (Vec::new(), path),
    };
    let parent = parents
        .into_iter()
        .try_fold(config, |object, name| object.get_mut(name)?.as_object_mut())?;
    Some((parent, key))
}

/// Takes the path out; the other keys keep their order.
fn take_out(
    artifact: &ArtifactId,
    config: &mut serde_json::Map<String, serde_json::Value>,
    path: &str,
) {
    if let Some((parent, key)) = parent_of(artifact, config, path) {
        parent.shift_remove(key);
    }
}

/// Sets the value of a path the file holds; the key keeps its place.
fn put_in_place(
    artifact: &ArtifactId,
    config: &mut serde_json::Map<String, serde_json::Value>,
    path: &str,
    value: serde_json::Value,
) {
    if let Some((parent, key)) = parent_of(artifact, config, path) {
        parent.insert(key.to_string(), value);
    }
}

/// The bytes a removal writes to `opencode.json`: `config` (see [`opencode_removal`]) through
/// the apply's writer, which keeps the raw bytes of a `model` or `small_model` the removal leaves
/// as `current` (the file's text now) holds it. A model the removal puts back is written as the
/// writer writes any value: equal in value to the earlier one, not byte for byte.
pub(crate) fn render_opencode_config_removal(
    current: &str,
    config: &serde_json::Map<String, serde_json::Value>,
) -> Result<String, String> {
    crate::commands::serialize_opencode_preserving_models(
        current,
        &serde_json::Value::Object(config.clone()),
    )
}

/// The bytes a removal writes to `tui.json`: `config` through the apply's writer, which keeps no
/// bytes of the file as it is.
pub(crate) fn render_opencode_tui_removal(
    config: serde_json::Map<String, serde_json::Value>,
) -> Result<String, String> {
    crate::opencode_tui::render(config)
}

#[cfg(test)]
mod tests {
    use super::super::{after_write, created_object_digest, ReplacedValue};
    use super::*;
    use serde_json::{json, Map, Value};
    use std::path::PathBuf;

    fn temp_dir(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("opencode-removal-{label}-{nonce}"))
    }

    const CONFIG: ArtifactId = ArtifactId::OpenCodeConfig;

    fn object(value: Value) -> Map<String, Value> {
        value.as_object().expect("an object").clone()
    }

    /// What a record knows: each owned path with the digest of `value` (an object path with
    /// the created-object digest), each earlier value with its digest and transaction.
    fn knows(
        owned: &[(&str, Value)],
        objects: &[&str],
        replaced: &[(&str, Value, &str)],
        origin_unknown: &[&str],
    ) -> EarlierValues {
        let mut values = EarlierValues::default();
        for (path, value) in owned {
            values.owned.insert(
                path.to_string(),
                crate::claude_settings::value_digest(value),
            );
        }
        for path in objects {
            values
                .owned
                .insert(path.to_string(), created_object_digest());
        }
        for (path, value, transaction) in replaced {
            values.replaced.insert(
                path.to_string(),
                ReplacedValue {
                    digest: crate::claude_settings::value_digest(value),
                    transaction: transaction.to_string(),
                },
            );
        }
        values.origin_unknown = origin_unknown.iter().map(|p| p.to_string()).collect();
        values
    }

    fn backups(entries: &[(&str, Value)]) -> BTreeMap<String, Map<String, Value>> {
        entries
            .iter()
            .map(|(id, config)| (id.to_string(), object(config.clone())))
            .collect()
    }

    fn remove(
        installed: &Value,
        known: &EarlierValues,
        backups: &BTreeMap<String, Map<String, Value>>,
    ) -> Removal {
        opencode_removal(
            &CONFIG,
            &object(installed.clone()),
            RecordKnows::PerPath(known),
            backups,
        )
    }

    fn outcomes(pairs: &[(&str, PathOutcome)]) -> BTreeMap<String, PathOutcome> {
        pairs.iter().map(|(p, o)| (p.to_string(), *o)).collect()
    }

    fn text(config: &Map<String, Value>) -> String {
        serde_json::to_string(config).unwrap()
    }

    #[test]
    fn a_model_path_follows_the_rule_of_every_other_value() {
        let installed = json!({"model": "app/large", "small_model": "app/small", "share": "x"});
        let known = knows(
            &[
                ("model", json!("app/large")),
                ("small_model", json!("app/small")),
            ],
            &[],
            &[("model", json!("mine/large"), "1")],
            &[],
        );
        let backup = backups(&[("1", json!({"model": "mine/large"}))]);
        let removal = remove(&installed, &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[
                ("model", PathOutcome::Restored),
                ("small_model", PathOutcome::Removed)
            ])
        );
        assert_eq!(
            text(&removal.config),
            text(&object(json!({"model": "mine/large", "share": "x"})))
        );
        // An earlier model no backup proves stays as the app set it; the other model still goes.
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[
                ("model", PathOutcome::LeftUnproven),
                ("small_model", PathOutcome::Removed)
            ])
        );
        assert_eq!(removal.config["model"], "app/large");
        // A model the user changed since is theirs, and one the file no longer holds has no outcome.
        let changed = json!({"model": "mine/other", "share": "x"});
        let removal = remove(&changed, &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("model", PathOutcome::LeftChanged)])
        );
        assert_eq!(text(&removal.config), text(&object(changed)));
    }

    #[test]
    fn a_path_absent_from_the_file_has_no_outcome_and_is_not_restored() {
        let known = knows(
            &[("share", json!("disabled"))],
            &[],
            &[("share", json!("manual"), "1")],
            &[],
        );
        let backup = backups(&[("1", json!({"share": "manual"}))]);
        let removal = remove(&json!({"theme": 1}), &known, &backup);
        assert!(removal.outcomes.is_empty());
        assert_eq!(text(&removal.config), r#"{"theme":1}"#);
        assert_eq!(removal.leaves, crate::claude_settings::Leaves::default());
    }

    #[test]
    fn a_value_with_another_digest_is_left_changed() {
        let known = knows(&[("share", json!("disabled"))], &[], &[], &[]);
        let removal = remove(&json!({"share": "manual"}), &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[("share", PathOutcome::LeftChanged)])
        );
        assert_eq!(text(&removal.config), r#"{"share":"manual"}"#);
    }

    #[test]
    fn a_reordered_permission_block_is_left_changed() {
        let owned = json!({"bash": {"*": "allow", "rm *": "deny"}});
        let installed = json!({"permission": {"bash": {"rm *": "deny", "*": "allow"}}});
        let known = knows(&[("permission", owned)], &[], &[], &[]);
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[("permission", PathOutcome::LeftChanged)])
        );
        assert_eq!(text(&removal.config), text(&object(installed)));
    }

    #[test]
    fn a_path_of_unknown_origin_is_left() {
        let known = knows(&[("share", json!("disabled"))], &[], &[], &["share"]);
        let removal = remove(&json!({"share": "disabled"}), &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[("share", PathOutcome::LeftUnknown)])
        );
        assert_eq!(text(&removal.config), r#"{"share":"disabled"}"#);
    }

    #[test]
    fn a_proven_earlier_value_is_restored_in_place() {
        let installed = json!({"a": 1, "share": "disabled", "b": 2, "c": 3});
        let known = knows(
            &[("share", json!("disabled"))],
            &[],
            &[("share", json!("manual"), "7")],
            &[],
        );
        let backup = backups(&[("7", json!({"share": "manual", "other": true}))]);
        let removal = remove(&installed, &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("share", PathOutcome::Restored)])
        );
        assert_eq!(
            text(&removal.config),
            r#"{"a":1,"share":"manual","b":2,"c":3}"#
        );
        assert_eq!(removal.leaves.restored, ["share"]);
        assert!(removal.leaves.removed.is_empty());
        assert!(removal.changes_values());
    }

    #[test]
    fn an_earlier_value_that_cannot_be_proven_is_left() {
        let installed = json!({"share": "disabled"});
        let known = knows(
            &[("share", json!("disabled"))],
            &[],
            &[("share", json!("manual"), "7")],
            &[],
        );
        for (case, backup) in [
            ("no backup", backups(&[])),
            (
                "another transaction",
                backups(&[("8", json!({"share": "manual"}))]),
            ),
            ("path missing", backups(&[("7", json!({"snapshot": true}))])),
            (
                "another digest",
                backups(&[("7", json!({"share": "auto"}))]),
            ),
        ] {
            let removal = remove(&installed, &known, &backup);
            assert_eq!(
                removal.outcomes,
                outcomes(&[("share", PathOutcome::LeftUnproven)]),
                "{case}"
            );
            assert_eq!(text(&removal.config), r#"{"share":"disabled"}"#, "{case}");
            assert!(!removal.changes_values(), "{case}");
        }
    }

    #[test]
    fn a_left_global_permission_keeps_the_plan_and_explore_restrictions() {
        // The agent blocks exist only to close what the global block re-opens for OpenCode's
        // read-only agents (`MANAGED_AGENT_PERMISSIONS`). While the global block stays, they stay.
        let global = json!({"edit": {"*": "ask", "src/**": "allow"}, "task": "allow"});
        let plan = json!({"edit": {"*": "deny"}});
        let explore = json!({"*": "deny"});
        let installed = json!({
            "permission": global.clone(),
            "agent": {"plan": {"permission": plan.clone()}, "explore": {"permission": explore.clone()}}
        });
        let owned = [
            ("permission", global.clone()),
            ("agent.plan.permission", plan),
            ("agent.explore.permission", explore),
        ];
        let edited = json!({
            "permission": {"edit": {"*": "ask", "src/**": "allow", "lib/**": "allow"}},
            "agent": installed["agent"].clone()
        });
        let mut decoupled = Vec::new();
        for (case, installed, known) in [
            (
                "left unproven",
                installed.clone(),
                knows(
                    &owned,
                    &[],
                    &[("permission", json!({"edit": "ask"}), "7")],
                    &[],
                ),
            ),
            (
                "left unknown",
                installed.clone(),
                knows(&owned, &[], &[], &["permission"]),
            ),
            ("left changed", edited, knows(&owned, &[], &[], &[])),
        ] {
            let removal = remove(&installed, &known, &BTreeMap::new());
            assert!(removal.config.contains_key("permission"), "{case}");
            if removal
                .leaves
                .removed
                .iter()
                .any(|p| p.starts_with("agent."))
            {
                decoupled.push(format!("{case}: removed {:?}", removal.leaves.removed));
            }
        }
        assert!(decoupled.is_empty(), "global block stays, {decoupled:?}");
    }

    #[test]
    fn a_global_permission_the_record_no_longer_owns_keeps_the_agent_restrictions() {
        // A record pass after the user edits the global block ends its ownership, so the next
        // removal has no outcome for it. The block still stays, and so do the agents' blocks.
        let plan = json!({"edit": {"*": "deny"}});
        let explore = json!({"*": "deny"});
        let installed = json!({
            "share": "disabled",
            "permission": {"edit": {"*": "allow"}},
            "agent": {"plan": {"permission": plan.clone()}, "explore": {"permission": explore.clone()}}
        });
        let known = knows(
            &[
                ("share", json!("disabled")),
                ("agent.plan.permission", plan),
                ("agent.explore.permission", explore),
            ],
            &[],
            &[],
            &[],
        );
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[
                ("share", PathOutcome::Removed),
                ("agent.plan.permission", PathOutcome::LeftWithGlobal),
                ("agent.explore.permission", PathOutcome::LeftWithGlobal),
            ])
        );
        let mut expected = object(installed);
        expected.shift_remove("share");
        assert_eq!(text(&removal.config), text(&expected));
        assert_eq!(removal.leaves.removed, ["share"]);
        assert_eq!(
            removal.leaves.left_rules,
            [
                "permission",
                "agent.explore.permission",
                "agent.plan.permission"
            ]
        );
    }

    #[test]
    fn an_agent_restriction_with_an_earlier_value_stays_while_the_global_block_stays() {
        let plan = json!({"edit": {"*": "deny"}});
        let earlier = json!({"edit": "ask"});
        let installed = json!({
            "permission": {"edit": {"*": "allow"}},
            "agent": {"plan": {"permission": plan.clone()}}
        });
        let backups = BTreeMap::from([(
            "7".to_string(),
            object(json!({"agent": {"plan": {"permission": earlier.clone()}}})),
        )]);
        let known = knows(
            &[("agent.plan.permission", plan)],
            &[],
            &[("agent.plan.permission", earlier, "7")],
            &[],
        );
        let removal = remove(&installed, &known, &backups);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("agent.plan.permission", PathOutcome::LeftWithGlobal)])
        );
        assert_eq!(text(&removal.config), text(&object(installed)));
        assert!(!removal.changes_values());
    }

    #[test]
    fn agent_restrictions_go_with_a_global_permission_that_goes_or_is_restored() {
        let global = json!({"edit": {"*": "ask"}});
        let earlier = json!({"edit": "ask"});
        let plan = json!({"edit": {"*": "deny"}});
        let installed = json!({
            "permission": global.clone(),
            "agent": {"plan": {"permission": plan.clone()}}
        });
        let owned = [("permission", global), ("agent.plan.permission", plan)];
        let removed = remove(&installed, &knows(&owned, &[], &[], &[]), &BTreeMap::new());
        assert_eq!(
            removed.outcomes,
            outcomes(&[
                ("permission", PathOutcome::Removed),
                ("agent.plan.permission", PathOutcome::Removed),
            ])
        );
        assert!(removed.leaves.left_rules.is_empty());
        let backups = BTreeMap::from([(
            "7".to_string(),
            object(json!({"permission": earlier.clone()})),
        )]);
        let restored = remove(
            &installed,
            &knows(&owned, &[], &[("permission", earlier.clone(), "7")], &[]),
            &backups,
        );
        assert_eq!(
            restored.outcomes,
            outcomes(&[
                ("permission", PathOutcome::Restored),
                ("agent.plan.permission", PathOutcome::Removed),
            ])
        );
        assert_eq!(restored.config["permission"], earlier);
        assert!(restored.leaves.left_rules.is_empty());
    }

    #[test]
    fn a_value_of_the_apps_alone_is_removed_and_the_others_keep_their_order() {
        let installed = json!({"a": 1, "share": "disabled", "b": 2, "c": 3});
        let known = knows(&[("share", json!("disabled"))], &[], &[], &[]);
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[("share", PathOutcome::Removed)])
        );
        assert_eq!(text(&removal.config), r#"{"a":1,"b":2,"c":3}"#);
        assert_eq!(removal.leaves.removed, ["share"]);
        assert!(removal.leaves.restored.is_empty());
        assert!(removal.changes_values());
    }

    #[test]
    fn a_changed_value_with_an_earlier_value_is_left_changed() {
        let known = knows(
            &[("share", json!("disabled"))],
            &[],
            &[("share", json!("manual"), "7")],
            &[],
        );
        let backup = backups(&[("7", json!({"share": "manual"}))]);
        let removal = remove(&json!({"share": "auto"}), &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("share", PathOutcome::LeftChanged)])
        );
        assert_eq!(text(&removal.config), r#"{"share":"auto"}"#);
    }

    #[test]
    fn a_hand_edited_record_with_both_marks_is_left() {
        // The record pass never writes both; a record edited by hand must not restore.
        let known = knows(
            &[("share", json!("disabled"))],
            &[],
            &[("share", json!("manual"), "7")],
            &["share"],
        );
        let backup = backups(&[("7", json!({"share": "manual"}))]);
        let removal = remove(&json!({"share": "disabled"}), &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("share", PathOutcome::LeftUnknown)])
        );
        assert_eq!(text(&removal.config), r#"{"share":"disabled"}"#);
    }

    #[test]
    fn the_earlier_entry_has_the_config_pair_right_after_the_package() {
        let entry = |words: &[&str]| {
            json!({
                "type": "local",
                "command": words,
                "environment": {"PLAYWRIGHT_BROWSERS_PATH": "/b"},
                "enabled": true,
            })
        };
        let rendered = entry(&[
            "/bin/sh",
            "-c",
            "script",
            "/prefix",
            "/output",
            "@playwright/mcp@0.0.83",
            "--browser",
            "chrome",
            "--isolated",
            "--no-webmcp",
        ]);
        // The words of the entry in `templates/opencode.json` of 2026.12.1, in its order.
        let as_2026_12_1_wrote_it = entry(&[
            "/bin/sh",
            "-c",
            "script",
            "/prefix",
            "/output",
            "@playwright/mcp@0.0.83",
            "--config",
            "/somewhere/.config/playwright-mcp/config.json",
            "--browser",
            "chrome",
            "--isolated",
            "--no-webmcp",
        ]);
        let earlier = with_the_earlier_config_pair(
            &rendered,
            Path::new("/somewhere/.config/playwright-mcp/config.json"),
        )
        .expect("an entry with a package word");
        assert_eq!(earlier.to_string(), as_2026_12_1_wrote_it.to_string());
        assert!(
            with_the_earlier_config_pair(&json!({"command": ["npx"]}), Path::new("/f")).is_none()
        );
    }

    #[test]
    fn an_earlier_playwright_entry_is_restored_and_only_its_path_is_reported() {
        let apps = json!({"type": "local", "command": ["npx", "@playwright/mcp@1"]});
        let users = json!({"type": "local", "environment": {"TOKEN": "DUMMY-SECRET-5e1"}});
        let installed = json!({
            "mcp": {"playwright": apps, "theirs": {"url": "DUMMY-URL-6f2"}},
            "provider": {"mine": {"options": {"apiKey": "DUMMY-KEY-7a3"}}},
        });
        let known = knows(
            &[("mcp.playwright", apps.clone())],
            &[],
            &[("mcp.playwright", users.clone(), "7")],
            &[],
        );
        let backup = backups(&[(
            "7",
            json!({"mcp": {"playwright": users}, "provider": {"old": "DUMMY-KEY-8b4"}}),
        )]);
        let removal = remove(&installed, &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("mcp.playwright", PathOutcome::Restored)])
        );
        assert_eq!(removal.config["mcp"]["playwright"], users);
        assert_eq!(
            removal.config["mcp"]
                .as_object()
                .unwrap()
                .keys()
                .collect::<Vec<_>>(),
            ["playwright", "theirs"]
        );
        assert_eq!(removal.config["provider"], installed["provider"]);
        let shown = [
            format!("{:?}", removal.outcomes),
            format!("{:?}", removal.leaves),
            serde_json::to_string(&removal.leaves).unwrap(),
        ];
        for dummy in [
            "DUMMY-SECRET-5e1",
            "DUMMY-URL-6f2",
            "DUMMY-KEY-7a3",
            "DUMMY-KEY-8b4",
        ] {
            for shown in &shown {
                assert!(!shown.contains(dummy), "{dummy} in {shown}");
            }
        }
        assert_eq!(removal.leaves.restored, ["mcp.playwright"]);
    }

    #[test]
    fn an_agent_entry_the_app_created_goes_once_it_is_empty() {
        let installed = json!({
            "share": "disabled",
            "agent": {"inspector": {"model": "cheap/fast"}},
        });
        let known = knows(
            &[("agent.inspector.model", json!("cheap/fast"))],
            &["agent", "agent.inspector"],
            &[],
            &[],
        );
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            removal.outcomes,
            outcomes(&[("agent.inspector.model", PathOutcome::Removed)])
        );
        assert_eq!(text(&removal.config), r#"{"share":"disabled"}"#);
        assert_eq!(removal.leaves.removed, ["agent.inspector.model"]);
    }

    #[test]
    fn an_agent_entry_the_user_created_stays_also_when_empty() {
        let installed = json!({"agent": {"inspector": {"model": "cheap/fast"}}});
        let known = knows(
            &[("agent.inspector.model", json!("cheap/fast"))],
            &["agent"],
            &[],
            &[],
        );
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(text(&removal.config), r#"{"agent":{"inspector":{}}}"#);
        // Neither object owned: both stay.
        let known = knows(
            &[("agent.inspector.model", json!("cheap/fast"))],
            &[],
            &[],
            &[],
        );
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(text(&removal.config), r#"{"agent":{"inspector":{}}}"#);
    }

    #[test]
    fn an_mcp_object_with_a_server_of_the_users_stays() {
        let entry = json!({"type": "local"});
        let installed = json!({"mcp": {"theirs": {"type": "remote"}, "playwright": entry}});
        let known = knows(&[("mcp.playwright", entry)], &["mcp"], &[], &[]);
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            text(&removal.config),
            r#"{"mcp":{"theirs":{"type":"remote"}}}"#
        );
        assert_eq!(removal.leaves.removed, ["mcp.playwright"]);
    }

    #[test]
    fn dropping_an_empty_object_alone_is_no_change() {
        let installed = json!({"mcp": {}, "share": "x"});
        let known = knows(&[], &["mcp"], &[], &[]);
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(text(&removal.config), r#"{"share":"x"}"#);
        assert!(removal.outcomes.is_empty());
        assert!(!removal.changes_values());
    }

    #[test]
    fn a_path_the_artifact_does_not_manage_is_never_touched() {
        let installed = json!({
            "provider": {},
            "plugin": ["p"],
            "mcp": {"theirs": {"type": "remote"}},
            "agent": {"plan": {"model": "mine/plan"}},
            "theme": "dark",
        });
        // Each listed with the digest it has in the file, so only the path decides.
        let known = knows(
            &[
                ("plugin", json!(["p"])),
                ("mcp.theirs", json!({"type": "remote"})),
                ("agent.plan.model", json!("mine/plan")),
                ("theme", json!("dark")),
            ],
            &["provider"],
            &[("plugin", json!(["q"]), "7")],
            &[],
        );
        let backup = backups(&[("7", json!({"plugin": ["q"]}))]);
        let removal = remove(&installed, &known, &backup);
        assert!(removal.outcomes.is_empty(), "{:?}", removal.outcomes);
        assert_eq!(text(&removal.config), text(&object(installed.clone())));
        // `theme` is a path of tui.json, not of opencode.json; in tui.json it is the app's.
        let removal = opencode_removal(
            &ArtifactId::OpenCodeTui,
            &object(installed),
            RecordKnows::PerPath(&known),
            &backup,
        );
        assert_eq!(
            removal.outcomes,
            outcomes(&[("theme", PathOutcome::Removed)])
        );
        assert!(!removal.config.contains_key("theme"));
        assert!(removal.config.contains_key("provider"));
    }

    #[test]
    fn a_record_without_per_path_fields_takes_out_only_the_playwright_entry() {
        let installed = json!({
            "share": "disabled",
            "mcp": {"playwright": {"type": "local"}},
            "agent": {"plan": {"permission": {}}},
        });
        let removal = opencode_removal(
            &CONFIG,
            &object(installed.clone()),
            RecordKnows::Older {
                playwright_is_apps: true,
            },
            &BTreeMap::new(),
        );
        assert_eq!(
            removal.outcomes,
            outcomes(&[("mcp.playwright", PathOutcome::Removed)])
        );
        assert_eq!(
            text(&removal.config),
            r#"{"share":"disabled","mcp":{},"agent":{"plan":{"permission":{}}}}"#
        );
        assert_eq!(removal.leaves.removed, ["mcp.playwright"]);
        let removal = opencode_removal(
            &CONFIG,
            &object(installed.clone()),
            RecordKnows::Older {
                playwright_is_apps: false,
            },
            &BTreeMap::new(),
        );
        assert!(removal.outcomes.is_empty());
        assert_eq!(text(&removal.config), text(&object(installed)));
        assert!(!removal.changes_values());
        // tui.json has nothing to take out.
        let tui = json!({"theme": "system", "mcp": {"playwright": {}}});
        let removal = opencode_removal(
            &ArtifactId::OpenCodeTui,
            &object(tui.clone()),
            RecordKnows::Older {
                playwright_is_apps: true,
            },
            &BTreeMap::new(),
        );
        assert!(removal.outcomes.is_empty());
        assert_eq!(text(&removal.config), text(&object(tui)));
    }

    #[test]
    fn a_dotted_key_of_tui_json_never_walks_into_an_object() {
        let tui = ArtifactId::OpenCodeTui;
        let mut config = object(json!({"a": {"b": 1}}));
        take_out(&tui, &mut config, "a.b");
        assert_eq!(text(&config), r#"{"a":{"b":1}}"#);
        let mut config = object(json!({"a": {"b": 1}, "a.b": 2}));
        put_in_place(&tui, &mut config, "a.b", json!(3));
        assert_eq!(text(&config), r#"{"a":{"b":1},"a.b":3}"#);
        take_out(&tui, &mut config, "a.b");
        assert_eq!(text(&config), r#"{"a":{"b":1}}"#);
        // In opencode.json a dotted path is a path.
        let mut config = object(json!({"mcp": {"playwright": 1, "theirs": 2}}));
        take_out(&CONFIG, &mut config, "mcp.playwright");
        assert_eq!(text(&config), r#"{"mcp":{"theirs":2}}"#);
    }

    #[test]
    fn an_object_is_the_apps_only_with_the_created_object_digest() {
        let installed = json!({"agent": {}, "mcp": {}});
        let mut known = knows(&[], &["mcp"], &[], &[]);
        known.owned.insert(
            "agent".to_string(),
            crate::claude_settings::value_digest(&json!({"plan": {}})),
        );
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(text(&removal.config), r#"{"agent":{}}"#);
        assert!(removal.outcomes.is_empty());
    }

    #[test]
    fn restoring_the_value_the_file_holds_is_no_change() {
        // A record edited by hand: the earlier value is the app's own.
        let known = knows(
            &[("share", json!("disabled"))],
            &[],
            &[("share", json!("disabled"), "7")],
            &[],
        );
        let backup = backups(&[("7", json!({"share": "disabled"}))]);
        let removal = remove(&json!({"share": "disabled"}), &known, &backup);
        assert!(removal.outcomes.is_empty(), "{:?}", removal.outcomes);
        assert_eq!(removal.leaves, crate::claude_settings::Leaves::default());
        assert!(!removal.changes_values());
        assert_eq!(text(&removal.config), r#"{"share":"disabled"}"#);
    }

    #[test]
    fn a_path_whose_parent_is_no_object_is_absent() {
        let known = knows(
            &[
                ("agent.plan.permission", json!({})),
                ("mcp.playwright", json!({})),
            ],
            &[],
            &[],
            &[],
        );
        let installed = json!({"agent": {"plan": "mine"}, "mcp": "mine"});
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert!(removal.outcomes.is_empty());
        assert_eq!(text(&removal.config), text(&object(installed)));
        // In the backup: the earlier value cannot be read there.
        let apps = json!({"type": "local"});
        let known = knows(
            &[("mcp.playwright", apps.clone())],
            &[],
            &[("mcp.playwright", json!({"type": "mine"}), "7")],
            &[],
        );
        let backup = backups(&[("7", json!({"mcp": "mine"}))]);
        let removal = remove(&json!({"mcp": {"playwright": apps}}), &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("mcp.playwright", PathOutcome::LeftUnproven)])
        );
    }

    #[test]
    fn an_object_path_with_an_earlier_value_is_never_restored() {
        let installed = json!({"agent": {"inspector": {"model": "cheap/fast"}}});
        let known = knows(
            &[("agent.inspector.model", json!("cheap/fast"))],
            &["agent", "agent.inspector"],
            &[("agent", json!({"theirs": {}}), "7")],
            &[],
        );
        let backup = backups(&[("7", json!({"agent": {"theirs": {}}}))]);
        let removal = remove(&installed, &known, &backup);
        assert_eq!(
            removal.outcomes,
            outcomes(&[("agent.inspector.model", PathOutcome::Removed)])
        );
        assert!(removal.config.is_empty(), "{}", text(&removal.config));
    }

    #[test]
    fn an_agent_entry_the_app_created_stays_while_it_holds_a_key_of_the_users() {
        let installed = json!({
            "agent": {"inspector": {"model": "cheap/fast", "description": "mine"}},
        });
        let known = knows(
            &[("agent.inspector.model", json!("cheap/fast"))],
            &["agent", "agent.inspector"],
            &[],
            &[],
        );
        let removal = remove(&installed, &known, &BTreeMap::new());
        assert_eq!(
            text(&removal.config),
            r#"{"agent":{"inspector":{"description":"mine"}}}"#
        );
    }

    #[test]
    fn a_record_without_per_path_fields_and_no_playwright_entry_takes_nothing_out() {
        let installed = json!({"share": "disabled", "mcp": {"theirs": {}}});
        let removal = opencode_removal(
            &CONFIG,
            &object(installed.clone()),
            RecordKnows::Older {
                playwright_is_apps: true,
            },
            &BTreeMap::new(),
        );
        assert!(removal.outcomes.is_empty());
        assert!(!removal.changes_values());
        assert_eq!(text(&removal.config), text(&object(installed)));
    }

    fn temp_home(label: &str) -> PathBuf {
        let home = temp_dir(label).join("home");
        fs::create_dir_all(&home).unwrap();
        home
    }

    fn template(name: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../resources/default-workspace/templates")
            .join(name)
    }

    /// `current` as the apply writes it: the real render and merge of `opencode.json`.
    fn write_opencode_config(current: &str, home: &Path) -> String {
        let template: Value =
            serde_json::from_str(&fs::read_to_string(template("opencode.json")).unwrap()).unwrap();
        let rendered =
            crate::commands::render_expected_opencode_config(&template, home).expect("render");
        let installed: Value = serde_json::from_str(current).unwrap();
        let merged = crate::commands::merge_managed_opencode_config(
            &installed,
            &crate::commands::managed_opencode_install_projection(
                &installed,
                &rendered,
                &crate::commands::AppRoleModels::default(),
            ),
            &crate::commands::every_opencode_object(),
        );
        crate::commands::serialize_opencode_preserving_models(current, &merged).unwrap()
    }

    /// What the record knows after a write that turned `before` (`None`: no file) into
    /// `after`, in transaction `1`, as the record pass decides it.
    fn after(artifact: &ArtifactId, before: Option<&str>, after: &str) -> EarlierValues {
        let paths = |text: &str| {
            opencode_file_paths(artifact, &object(serde_json::from_str(text).unwrap()))
        };
        after_write(
            None,
            &before.map(paths).unwrap_or_default(),
            &paths(after),
            "1",
        )
    }

    /// A file of the user's in the writer's form: two-space indentation, a final newline,
    /// nothing serde normalises except the raw bytes of a `model` the writer keeps.
    const USERS_OPENCODE_JSON: &str = r#"{
  "model": "mine\/large",
  "share": "manual",
  "provider": {
    "mine": {
      "options": {
        "apiKey": "DUMMY-KEY-9c1"
      }
    }
  },
  "mcp": {
    "theirs": {
      "type": "remote",
      "url": "https://example.invalid/DUMMY-URL-0d2"
    },
    "playwright": {
      "type": "local",
      "environment": {
        "TOKEN": "DUMMY-SECRET-1e3"
      }
    }
  },
  "permission": {
    "bash": "ask"
  },
  "plugin": [
    "mine"
  ]
}
"#;

    #[test]
    fn a_write_then_a_removal_gives_back_a_writer_form_opencode_json_byte_for_byte() {
        let _lock = crate::test_env::guard::lock();
        let home = temp_home("opencode-bytes");
        let written = write_opencode_config(USERS_OPENCODE_JSON, &home);
        assert_ne!(written, USERS_OPENCODE_JSON);
        assert!(written.contains(r#""model": "mine\/large""#), "{written}");
        let known = after(&CONFIG, Some(USERS_OPENCODE_JSON), &written);
        let replaced: Vec<&String> = known.replaced.keys().collect();
        assert_eq!(replaced, ["mcp.playwright", "permission", "share"]);
        let backup = backups(&[("1", serde_json::from_str(USERS_OPENCODE_JSON).unwrap())]);
        let installed = object(serde_json::from_str(&written).unwrap());
        let removal = opencode_removal(&CONFIG, &installed, RecordKnows::PerPath(&known), &backup);
        assert_eq!(
            removal.leaves.restored,
            ["mcp.playwright", "permission", "share"]
        );
        assert!(!removal.leaves.removed.is_empty());
        let bytes = render_opencode_config_removal(&written, &removal.config).unwrap();
        let expected = USERS_OPENCODE_JSON
            .strip_suffix("\n}\n")
            .unwrap()
            .to_owned()
            + ",\n  \"$schema\": \"https://opencode.ai/config.json\"\n}\n";
        assert_eq!(bytes, expected);
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn a_removal_from_an_opencode_json_the_write_created_leaves_an_empty_object() {
        let _lock = crate::test_env::guard::lock();
        let home = temp_home("opencode-created");
        // The apply merges into `{}` when there is no file.
        let written = write_opencode_config("{}", &home);
        let known = after(&CONFIG, None, &written);
        assert!(known.replaced.is_empty());
        let installed = object(serde_json::from_str(&written).unwrap());
        let removal = opencode_removal(
            &CONFIG,
            &installed,
            RecordKnows::PerPath(&known),
            &BTreeMap::new(),
        );
        assert!(removal.changes_values());
        let bytes = render_opencode_config_removal(&written, &removal.config).unwrap();
        assert_eq!(
            bytes,
            "{\n  \"$schema\": \"https://opencode.ai/config.json\"\n}\n"
        );
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    const USERS_TUI_JSON: &str = r#"{
  "keybinds": {
    "leader": "ctrl+x"
  },
  "theme": "dark",
  "plugin": [
    "DUMMY-PLUGIN-2f4"
  ]
}
"#;

    #[test]
    fn a_write_then_a_removal_gives_back_a_writer_form_tui_json_byte_for_byte() {
        let dir = temp_home("tui-bytes");
        let dest = dir.join("tui.json");
        fs::write(&dest, USERS_TUI_JSON).unwrap();
        let tui = ArtifactId::OpenCodeTui;
        let written = crate::opencode_tui::render_install(&template("tui.json"), &dest).unwrap();
        assert_ne!(written, USERS_TUI_JSON);
        let known = after(&tui, Some(USERS_TUI_JSON), &written);
        let backup = backups(&[("1", serde_json::from_str(USERS_TUI_JSON).unwrap())]);
        let installed = object(serde_json::from_str(&written).unwrap());
        let removal = opencode_removal(&tui, &installed, RecordKnows::PerPath(&known), &backup);
        assert_eq!(removal.leaves.restored, ["theme"]);
        assert_eq!(removal.outcomes.len(), 5, "{:?}", removal.outcomes);
        assert_eq!(
            render_opencode_tui_removal(removal.config).unwrap(),
            USERS_TUI_JSON.strip_suffix("\n}\n").unwrap().to_owned()
                + ",\n  \"$schema\": \"https://opencode.ai/tui.json\"\n}\n"
        );

        // A file the write created keeps its schema.
        let created = dir.join("created.json");
        let written = crate::opencode_tui::render_install(&template("tui.json"), &created).unwrap();
        let known = after(&tui, None, &written);
        let installed = object(serde_json::from_str(&written).unwrap());
        let removal = opencode_removal(
            &tui,
            &installed,
            RecordKnows::PerPath(&known),
            &BTreeMap::new(),
        );
        assert_eq!(
            render_opencode_tui_removal(removal.config).unwrap(),
            "{\n  \"$schema\": \"https://opencode.ai/tui.json\"\n}\n"
        );
        let _ = fs::remove_dir_all(dir.parent().unwrap());
    }
}
