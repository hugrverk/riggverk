//! Taking the app's values out of `opencode.json` and `tui.json`, or putting the user's earlier
//! values back: the backup that holds an earlier value, what becomes of each path the record lists,
//! and the bytes to write. Wired into the planner, the apply and the undo from slice 6a-2 on.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{is_plain_relative, opencode_file_paths, EarlierValues};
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

/// What a record of `opencode.json` or `tui.json` knows when the app takes its values out.
#[allow(dead_code)] // Built by the planner, the apply and the undo from slice 6a-2 on.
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
    /// `model` or `small_model`: never taken out here.
    LeftModel,
    /// The file holds another value than the app wrote: the user's now.
    LeftChanged,
    /// Whose the value before the app's was is not known.
    LeftUnknown,
    /// The app went over an earlier value that can no longer be read as it was.
    LeftUnproven,
}

/// A file of `opencode.json` or `tui.json` with the app's values taken out. `config` is file
/// content: kept in memory, never printed or serialized, so the type has neither `Debug` nor
/// `Serialize`.
#[allow(dead_code)] // Read by the planner, the apply and the undo from slice 6a-2 on.
pub(crate) struct Removal {
    pub(crate) config: serde_json::Map<String, serde_json::Value>,
    /// One outcome per managed value path the record lists and the file holds (`model` and
    /// `small_model` whether the file holds them or not).
    pub(crate) outcomes: BTreeMap<String, PathOutcome>,
    /// The paths removed and restored, as the manifest keeps them for the undo.
    pub(crate) leaves: crate::claude_settings::Leaves,
}

impl Removal {
    /// Whether a value was removed or restored: only then is the file to be written. Dropping an
    /// empty object alone is no change.
    #[allow(dead_code)] // Called by the planner from slice 6a-2 on.
    pub(crate) fn changes_values(&self) -> bool {
        !self.leaves.removed.is_empty() || !self.leaves.restored.is_empty()
    }
}

/// `installed`, a file of `artifact` (`opencode.json` or `tui.json`), with the values the record
/// says are the app's taken out. Pure: no file is read. For each managed value path the record
/// owns, the first that holds of: `model` or `small_model`: left; absent from the file: nothing;
/// another digest than the owned one: left changed; of unknown origin: left; an earlier value
/// that the backup of its transaction (in `backups`, by transaction id) holds with the recorded
/// digest: restored in place; another earlier value: left unproven; else removed. Then each object
/// the record owns (the app created it) goes once it is empty, deepest first; one the user created
/// stays, also when empty. A record of an older version takes out only a Playwright entry proven
/// the app's, and drops no object. A path that is not a managed path of `artifact` is never
/// touched, whatever the record lists.
#[allow(dead_code)] // Called by the planner, the apply and the undo from slice 6a-2 on.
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
                take_out(&mut config, PLAYWRIGHT);
                outcomes.insert(PLAYWRIGHT.to_string(), PathOutcome::Removed);
            }
        }
        RecordKnows::PerPath(known) => {
            for (path, owned) in &known.owned {
                if file.objects.contains(path) {
                    continue;
                }
                let outcome = if *artifact == ArtifactId::OpenCodeConfig
                    && matches!(path.as_str(), "model" | "small_model")
                {
                    PathOutcome::LeftModel
                } else {
                    match file.values.get(path) {
                        None => continue,
                        Some(digest) if digest != owned => PathOutcome::LeftChanged,
                        Some(_) if known.origin_unknown.contains(path) => PathOutcome::LeftUnknown,
                        Some(_) => match known.replaced.get(path) {
                            None => {
                                take_out(&mut config, path);
                                PathOutcome::Removed
                            }
                            Some(entry) => {
                                let earlier = backups.get(&entry.transaction).and_then(|backup| {
                                    managed_value_at(artifact, backup, path).filter(|value| {
                                        crate::claude_settings::value_digest(value) == entry.digest
                                    })
                                });
                                match earlier {
                                    Some(value) => {
                                        put_in_place(&mut config, path, value.clone());
                                        PathOutcome::Restored
                                    }
                                    None => PathOutcome::LeftUnproven,
                                }
                            }
                        },
                    }
                };
                outcomes.insert(path.clone(), outcome);
            }
            let mut created: Vec<&String> = known
                .owned
                .keys()
                .filter(|path| file.objects.contains(*path))
                .collect();
            created.sort_by_key(|path| std::cmp::Reverse(path.matches('.').count()));
            for path in created {
                if object_at(&config, path).is_some_and(serde_json::Map::is_empty) {
                    take_out(&mut config, path);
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
    let leaves = crate::claude_settings::Leaves {
        removed: with(PathOutcome::Removed),
        restored: with(PathOutcome::Restored),
        ..Default::default()
    };
    Removal {
        config,
        outcomes,
        leaves,
    }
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

/// The object that holds the last key of a dotted path, and that key.
fn parent_of<'a, 'p>(
    config: &'a mut serde_json::Map<String, serde_json::Value>,
    path: &'p str,
) -> Option<(&'a mut serde_json::Map<String, serde_json::Value>, &'p str)> {
    let (parents, key) = match path.rsplit_once('.') {
        Some((parents, key)) => (parents.split('.').collect(), key),
        None => (Vec::new(), path),
    };
    let parent = parents
        .into_iter()
        .try_fold(config, |object, name| object.get_mut(name)?.as_object_mut())?;
    Some((parent, key))
}

/// Takes the path out; the other keys keep their order.
fn take_out(config: &mut serde_json::Map<String, serde_json::Value>, path: &str) {
    if let Some((parent, key)) = parent_of(config, path) {
        parent.shift_remove(key);
    }
}

/// Sets the value of a path the file holds; the key keeps its place.
fn put_in_place(
    config: &mut serde_json::Map<String, serde_json::Value>,
    path: &str,
    value: serde_json::Value,
) {
    if let Some((parent, key)) = parent_of(config, path) {
        parent.insert(key.to_string(), value);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{created_object_digest, ReplacedValue};
    use super::*;
    use serde_json::{json, Map, Value};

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
    fn a_model_path_is_left_whatever_the_record_says() {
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
                ("model", PathOutcome::LeftModel),
                ("small_model", PathOutcome::LeftModel)
            ])
        );
        assert_eq!(text(&removal.config), text(&object(installed)));
        assert!(!removal.changes_values());
        // Also when the file no longer holds it: the model row comes first.
        let removal = remove(&json!({}), &known, &backup);
        assert_eq!(removal.outcomes["model"], PathOutcome::LeftModel);
        assert!(removal.config.is_empty());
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
}
