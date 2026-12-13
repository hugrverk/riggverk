//! The keys the app manages in Claude Code's `settings.json`.
//!
//! `~/.claude/settings.json` is the user's file. The app manages three groups of leaf values in it.
//! While the `claude_config` target is on: `attribution.commit` and `attribution.pr`. Install sets
//! both to `""`, which hides Claude Code's `Co-Authored-By` commit trailer and its "Generated with
//! Claude Code" pull request line. While the `claude_skill_overrides` target is on:
//! `skillOverrides.<name>` set to `"name-only"` for the skills in [`ON_REQUEST_SKILLS`], so Claude
//! Code lists them by name and starts them only when asked for. While the `claude_code_mode` target
//! is on: `env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE` set to `"1"`, and no other key under `env`.
//! Every other key (`hooks`, `permissions`, ...) keeps its value and its place in the file. The
//! values are constants of the app; there is no bundled file.
//!
//! All groups are written and removed per leaf: an Update writes a leaf only where the key is
//! absent, and records it with the digest of the value (`ManagedArtifactRecord::owned_values`),
//! plus the `attribution`, `skillOverrides` or `env` object when it created it. Once the group's
//! target is off (and the Claude harness is on), the next Update removes exactly the recorded
//! leaves that still hold that value, and the object itself when the app created it and nothing is
//! left in it; uninstall does the same for all groups. A leaf the user changed is theirs from then
//! on. A value the user set, even `"name-only"`, `""` or `"1"`, is never written, recorded or
//! removed.
//!
//! The app writes attribution only where the user has not said anything about it: a file without
//! both keys. A file that already has one of them, custom text, `attribution: false` or the older
//! `includeCoAuthoredBy` setting is the user's own choice and stays as it is. Both keys set to `""`
//! are the app's only while the record says it wrote them; without the record they are the
//! user's own too. A record of an older version has no attribution entries: it owns both leaves
//! (not the object) while its `hash` is the digest of the two values (see [`owned_with_legacy`]).
//!
//! The file is read and written as strict JSON with the reader of the light-tier MCP files: a file
//! with comments, a trailing comma, a byte order mark or anything else that is not a JSON object
//! is refused whole, with a fixed reason and no file text, and never rewritten. A write uses
//! two-space indentation and a final newline.

use std::path::Path;

use serde_json::{Map, Value};

use crate::light_mcp::Refusal;

/// The key holding the two managed values.
pub const ATTRIBUTION: &str = "attribution";
/// The managed leaf keys, in the order they are written.
const MANAGED_KEYS: [&str; 2] = ["commit", "pr"];
/// The setting older Claude Code versions read before `attribution`. Never written.
const LEGACY_KEY: &str = "includeCoAuthoredBy";

/// Why nothing is written while `CLAUDE_CONFIG_DIR` is set.
pub const CONFIG_DIR_REASON: &str =
    "CLAUDE_CONFIG_DIR is set; Riggverk only edits ~/.claude/settings.json";

/// Why a file whose `attribution` key has a type nobody writes is left alone. A fixed phrase.
const UNEXPECTED_TYPE_REASON: &str =
    "settings.json: attribution has an unexpected type; the app writes nothing";

/// The skills Claude Code lists by name only while `claude_skill_overrides` is on: the ones that
/// start on request, in the order they are written. Measured with Claude Code 2.1.323: a
/// name-only skill still starts when a request asks for it in plain words.
/// The routing checker also excludes `tdd` from automatic routes. Keep its description
/// visible here so Claude can recognize explicit requests such as "test first".
pub const ON_REQUEST_SKILLS: [&str; 6] = [
    "grill-me",
    "retro",
    "orchestrate",
    "adversarial-implementation",
    "adversarial-review",
    "adversarial-test",
];
/// Legacy keys can only be removed when the managed record still proves ownership.
const RETIRED_OVERRIDES: &[&str] = &["raise-the-bar"];
/// The key holding the overrides, and the value written for each skill.
pub const OVERRIDES: &str = "skillOverrides";
const OVERRIDE_VALUE: &str = "name-only";

/// Why a file whose `skillOverrides` key is not an object is left alone. A fixed phrase.
const OVERRIDES_TYPE_REASON: &str =
    "settings.json: skillOverrides has an unexpected type; the app writes nothing";
/// The key holding the Code Mode leaf. Every other key under it is the user's.
pub const ENV: &str = "env";
/// The Code Mode leaf's key under `env`, and the value written for it.
pub const CODE_MODE_KEY: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";
const CODE_MODE_VALUE: &str = "1";

/// Why a file whose `env` key is not an object is left alone. A fixed phrase.
const ENV_TYPE_REASON: &str = "settings.json: env has an unexpected type; the app writes nothing";

/// Whether an environment value moves Claude Code's config folder away from `~/.claude`.
pub fn config_dir_override_for(value: Option<&str>) -> bool {
    value.is_some_and(|value| !value.trim().is_empty())
}

/// [`config_dir_override_for`] with `CLAUDE_CONFIG_DIR` from the app's own environment. Claude
/// Code then reads that folder, so `~/.claude/settings.json` would change nothing it sees.
pub fn config_dir_override() -> bool {
    #[cfg(test)]
    {
        test_override::get()
    }
    #[cfg(not(test))]
    {
        config_dir_override_for(std::env::var("CLAUDE_CONFIG_DIR").ok().as_deref())
    }
}

/// Per-thread replacement of the environment variable, so a test never changes the process
/// environment: it reads as unset unless a test sets it here.
#[cfg(test)]
pub(crate) mod test_override {
    use std::cell::Cell;

    thread_local! {
        static SET: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn get() -> bool {
        SET.with(Cell::get)
    }

    pub(crate) struct Guard;

    impl Drop for Guard {
        fn drop(&mut self) {
            SET.with(|cell| cell.set(false));
        }
    }

    /// `CLAUDE_CONFIG_DIR` reads as set on this thread until the guard drops.
    pub(crate) fn set() -> Guard {
        SET.with(|cell| cell.set(true));
        Guard
    }
}

/// The managed values written by install, as the projection of a file that holds them.
pub fn managed_values() -> Map<String, Value> {
    MANAGED_KEYS
        .iter()
        .map(|key| ((*key).to_string(), Value::String(String::new())))
        .collect()
}

/// Reads a `settings.json` (installed or backup): `Ok(None)` when there is none.
pub fn read(path: &Path) -> Result<Option<Map<String, Value>>, Refusal> {
    crate::light_mcp::read_object(path)
}

/// What `config` holds of the managed values: the leaf values it has under `attribution`, or
/// the whole `attribution` value when that is not an object. Nothing else of the file.
pub fn managed_projection(config: &Map<String, Value>) -> Map<String, Value> {
    match config.get(ATTRIBUTION) {
        None => Map::new(),
        Some(Value::Object(attribution)) => MANAGED_KEYS
            .iter()
            .filter_map(|key| {
                attribution
                    .get(*key)
                    .map(|value| ((*key).to_string(), value.clone()))
            })
            .collect(),
        Some(other) => {
            let mut projection = Map::new();
            projection.insert(ATTRIBUTION.to_string(), other.clone());
            projection
        }
    }
}

/// How a `settings.json` stands against the managed values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Assessment {
    /// There is no file.
    Absent,
    /// The file says nothing about attribution: install adds the two values.
    Missing,
    /// Both values are `""`. Whether the app wrote them is for the ownership record to say.
    Hidden,
    /// The user set attribution themselves (one key, custom text, `attribution: false`,
    /// `includeCoAuthoredBy`): left as it is.
    UserSet,
    /// `attribution` has a type nobody writes.
    UnexpectedType,
    /// The file is not one the app edits.
    Refused(Refusal),
}

/// How the contents of a readable file stand.
pub fn classify(config: &Map<String, Value>) -> Assessment {
    match config.get(ATTRIBUTION) {
        Some(Value::Object(attribution)) => {
            let set: Vec<Option<&Value>> = MANAGED_KEYS
                .iter()
                .map(|key| attribution.get(*key))
                .collect();
            if set
                .iter()
                .all(|value| *value == Some(&Value::String(String::new())))
            {
                Assessment::Hidden
            } else if set.iter().any(Option::is_some) || config.contains_key(LEGACY_KEY) {
                Assessment::UserSet
            } else {
                Assessment::Missing
            }
        }
        // `false` is how some setups switch attribution off: the user's own choice.
        Some(Value::Bool(false)) => Assessment::UserSet,
        Some(_) => Assessment::UnexpectedType,
        None if config.contains_key(LEGACY_KEY) => Assessment::UserSet,
        None => Assessment::Missing,
    }
}

pub fn assess(dest: &Path) -> Assessment {
    match read(dest) {
        Err(refusal) => Assessment::Refused(refusal),
        Ok(None) => Assessment::Absent,
        Ok(Some(config)) => classify(&config),
    }
}

/// Why a `settings.json` the app does not edit is left alone, for the review. A fixed phrase.
pub fn refusal_reason(refusal: Refusal) -> String {
    format!(
        "settings.json: {}; the app edits strict JSON only and writes nothing",
        refusal.message()
    )
}

/// Why the file is left alone when its state is the reason; `None` for the states that are not
/// conflicts.
#[cfg(test)]
pub fn conflict_reason(assessment: &Assessment) -> Option<String> {
    match assessment {
        Assessment::Refused(refusal) => Some(refusal_reason(*refusal)),
        Assessment::UnexpectedType => Some(UNEXPECTED_TYPE_REASON.to_string()),
        Assessment::Absent | Assessment::Missing | Assessment::Hidden | Assessment::UserSet => None,
    }
}

/// The content an install of the attribution values alone writes: the file at `dest` (or an
/// empty one) with the two values added. Only a file that says nothing about attribution is
/// written; any other state is refused.
#[cfg(test)]
pub fn render_install(dest: &Path) -> Result<String, String> {
    let wanted = Wanted {
        attribution: true,
        overrides: false,
        code_mode: false,
    };
    match plan(dest, wanted, &Owned::new()) {
        Outcome::Write { content, .. } => Ok(content),
        Outcome::Conflict(reason) => Err(format!("refusing to change {reason}")),
        Outcome::Current { .. } | Outcome::UsersAttribution => Err(
            "refusing to change settings.json: it already says how attribution is shown"
                .to_string(),
        ),
    }
}

/// The installed file with the leaves `leaves` says the write changed undone as [`restore_group`]
/// does, in all groups; everything else stays as it is now. Without `leaves` (a manifest of
/// 2026.11.14 or earlier), or with only `leaves.attribution` for the two values (the version
/// before the attribution paths), the two values are put back as `backup` had them (and the ones
/// it lacked taken out again), and an `attribution` object the apply created goes with them. An
/// installed file or a backup that no longer reads as strict JSON, or whose `attribution` is not
/// an object where it must be, is an error: nothing is written. An undo gets here only while the
/// attribution values are as the write left them (`artifact_unchanged_since_apply` compares them);
/// a changed one refuses the undo of the file as a whole.
pub fn render_restored(
    installed: &Path,
    backup: &Path,
    leaves: Option<&Leaves>,
) -> Result<String, String> {
    let mut current = read(installed)
        .map_err(|refusal| {
            format!(
                "installed settings.json cannot be restored: {}",
                refusal.message()
            )
        })?
        .ok_or_else(|| "installed settings.json is missing".to_string())?;
    let previous = read(backup)
        .map_err(|refusal| format!("backup of settings.json is unusable: {}", refusal.message()))?
        .ok_or_else(|| "backup of settings.json is missing".to_string())?;
    let restore_as_backup = leaves.is_none_or(|leaves| {
        leaves.attribution && !leaves.added.iter().any(|path| is_attribution(path))
    });
    // A write that did not add the attribution values left them as they were: they stay,
    // whatever the user keeps there (`attribution: false` included).
    if restore_as_backup && managed_projection(&current) != managed_projection(&previous) {
        let backup_attribution = match previous.get(ATTRIBUTION) {
            None => None,
            Some(Value::Object(attribution)) => Some(attribution),
            // `attribution: false` is the user's and was never planned for a write.
            Some(_) => return Err("backup of settings.json is unusable: attribution".to_string()),
        };
        match current.get_mut(ATTRIBUTION) {
            // The user removed it since: the managed values are gone, nothing is added back.
            None => {}
            Some(Value::Object(attribution)) => {
                for key in MANAGED_KEYS {
                    match backup_attribution.and_then(|backed_up| backed_up.get(key)) {
                        Some(value) => {
                            attribution.insert(key.to_string(), value.clone());
                        }
                        None => {
                            attribution.shift_remove(key);
                        }
                    }
                }
                if backup_attribution.is_none() && attribution.is_empty() {
                    current.shift_remove(ATTRIBUTION);
                }
            }
            Some(_) => {
                return Err(
                    "installed settings.json cannot be restored: attribution has an unexpected type"
                        .to_string(),
                );
            }
        }
    }
    if let Some(leaves) = leaves {
        let empty = Value::String(String::new());
        restore_group(
            &mut current,
            leaves,
            ATTRIBUTION,
            &empty,
            leaves.created_attribution,
        )?;
        restore_group(
            &mut current,
            leaves,
            OVERRIDES,
            &override_value(),
            leaves.created_object,
        )?;
        restore_group(
            &mut current,
            leaves,
            ENV,
            &code_mode_value(),
            leaves.created_env,
        )?;
    }
    render(current)
}

/// Which groups of values the enabled targets want in the file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Wanted {
    pub attribution: bool,
    pub overrides: bool,
    pub code_mode: bool,
}

/// The leaves the app owns, as its record holds them: JSON path to the digest of the value.
pub type Owned = std::collections::BTreeMap<String, String>;

/// What one write changes, per leaf, for the review, the status and the ownership record. The
/// transaction manifest keeps it too, so that an undo touches only what that write did.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Leaves {
    /// The two attribution values are added (their paths are in `added` too; manifests of the
    /// version before the attribution paths have this alone).
    pub attribution: bool,
    /// The paths of the leaves added (`attribution.commit`, `skillOverrides.retro`), and of the
    /// ones removed.
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// The write creates the `skillOverrides` object, or takes away the one the app created. For
    /// the Playwright entry of an MCP file, which reuses these leaves, its servers key.
    pub created_object: bool,
    pub dropped_object: bool,
    /// The same for the `attribution` object.
    pub created_attribution: bool,
    pub dropped_attribution: bool,
    /// The same for the `env` object. Left out when false, so the other manifests read as before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub created_env: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dropped_env: bool,
    /// `opencode.json` and `tui.json` only: the paths whose earlier value of the user's the write
    /// put back in place of the app's. Left out when empty, so the other manifests read as before.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub restored: Vec<String>,
    /// `opencode.json` only: the leaves are those of a regular write, which took out or put back
    /// the models listed (see `managed_state::opencode_removal::stale_models`), not of a removal of
    /// the app's values. Left out when false, so the other manifests read as before.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub of_write: bool,
    /// `opencode.json` only: the permission blocks a removal of the app's values leaves in place,
    /// the global `permission` block first and then the agents' blocks the app wrote, kept while
    /// it stays. The review names them; nothing else reads them. Left out when empty, so the other
    /// manifests read as before.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub left_rules: Vec<String>,
}

impl Leaves {
    fn is_empty(&self) -> bool {
        *self == Leaves::default()
    }

    /// Only Claude's own leaves may participate in its rollback. Other config formats
    /// share this struct, so the manifest validator scopes this check to Claude.
    pub(crate) fn valid_claude_paths(&self) -> bool {
        self.added.iter().chain(&self.removed).all(|path| {
            is_code_mode(path)
                || leaf_name(path, ATTRIBUTION).is_some_and(|key| MANAGED_KEYS.contains(&key))
                || leaf_name(path, OVERRIDES).is_some_and(|key| {
                    ON_REQUEST_SKILLS.contains(&key) || RETIRED_OVERRIDES.contains(&key)
                })
        })
    }

    /// Whether the write adds or removes anything of the overrides.
    pub fn touches_overrides(&self) -> bool {
        self.added.iter().any(|path| is_override(path))
            || self.removed.iter().any(|path| is_override(path))
            || self.created_object
            || self.dropped_object
    }

    /// Whether the write adds or removes the Code Mode leaf or the `env` object.
    pub fn touches_code_mode(&self) -> bool {
        self.added.iter().any(|path| is_code_mode(path))
            || self.removed.iter().any(|path| is_code_mode(path))
            || self.created_env
            || self.dropped_env
    }
}

/// Whether `path` is the path of the Code Mode leaf (`env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE`).
pub fn is_code_mode(path: &str) -> bool {
    leaf_name(path, ENV) == Some(CODE_MODE_KEY)
}

/// Whether `path` is the path of an override (`skillOverrides.retro`).
pub fn is_override(path: &str) -> bool {
    leaf_name(path, OVERRIDES).is_some()
}

/// Whether `path` is the path of an attribution leaf (`attribution.commit`).
pub fn is_attribution(path: &str) -> bool {
    leaf_name(path, ATTRIBUTION).is_some()
}

/// The paths of the two attribution leaves, in the order they are written.
pub fn attribution_paths() -> [String; 2] {
    MANAGED_KEYS.map(|key| format!("{ATTRIBUTION}.{key}"))
}

/// What a record owns: `owned_values`, and for a record without an attribution entry, both
/// attribution leaves (not the object) while `legacy_owner` (its `hash` is the digest of the two
/// values, the only ownership record versions before `owned_values` kept for them). Once this
/// version rewrites a record its `hash` follows `owned_values`, so the rule applies to one
/// record at most once.
pub fn owned_with_legacy(owned_values: Option<&Owned>, legacy_owner: bool) -> Owned {
    let mut owned = owned_values.cloned().unwrap_or_default();
    let has_attribution = owned
        .keys()
        .any(|path| path == ATTRIBUTION || is_attribution(path));
    if legacy_owner && !has_attribution {
        for path in attribution_paths() {
            let digest = written_digest(&path);
            owned.insert(path, digest);
        }
    }
    owned
}

/// Whether `owned` holds both attribution leaves: what the record's `hash` says to versions that
/// know no `owned_values`.
pub fn owns_attribution(owned: &Owned) -> bool {
    attribution_paths()
        .iter()
        .all(|path| owned.contains_key(path))
}

/// How the file stands against what the targets want and what the app owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Write `content` over the file whose full digest is `expected_installed_digest`
    /// ([`crate::stable_digest::ABSENT`] when there is none).
    Write {
        leaves: Leaves,
        content: String,
        expected_installed_digest: String,
    },
    /// Nothing to write; `file` is whether there is a file.
    Current { file: bool },
    /// Nothing to write, and the attribution the target wants is the user's own.
    UsersAttribution,
    /// The file is left alone; a fixed phrase, never file text.
    Conflict(String),
}

/// The path of the override of `name`.
pub fn override_path(name: &str) -> String {
    format!("{OVERRIDES}.{name}")
}

fn override_digest() -> String {
    value_digest(&Value::String(OVERRIDE_VALUE.to_string()))
}

/// The digest an ownership record keeps of a value. Keys count in the order they are written, so
/// a reordered object (a `permission` block) is another value.
pub(crate) fn value_digest(value: &Value) -> String {
    crate::stable_digest::bytes(serde_json::to_string(value).unwrap_or_default().as_bytes())
}

/// The digest an owned path is recorded with: the value written, or an empty object for the
/// `skillOverrides`, `attribution` or `env` object the app created.
fn written_digest(path: &str) -> String {
    if path == OVERRIDES || path == ATTRIBUTION || path == ENV {
        value_digest(&Value::Object(Map::new()))
    } else if is_attribution(path) {
        value_digest(&Value::String(String::new()))
    } else if is_code_mode(path) {
        value_digest(&code_mode_value())
    } else {
        override_digest()
    }
}

/// The paths of `owned` that `config` still holds as the app wrote them: a leaf with the
/// recorded digest, the object while it is an object.
pub fn still_owned(config: &Map<String, Value>, owned: &Owned) -> Owned {
    owned
        .iter()
        .filter(|(path, digest)| match path.split_once('.') {
            None => config.get(path.as_str()).is_some_and(Value::is_object),
            Some((object, name)) => config
                .get(object)
                .and_then(|value| value.get(name))
                .is_some_and(|value| value_digest(value) == **digest),
        })
        .map(|(path, digest)| (path.clone(), digest.clone()))
        .collect()
}

/// `owned` after a write that changed `leaves`.
pub fn owned_after(owned: Option<&Owned>, leaves: &Leaves) -> Owned {
    let mut next = owned.cloned().unwrap_or_default();
    for path in &leaves.removed {
        next.remove(path);
    }
    if leaves.dropped_object {
        next.remove(OVERRIDES);
    }
    if leaves.dropped_attribution {
        next.remove(ATTRIBUTION);
    }
    if leaves.dropped_env {
        next.remove(ENV);
    }
    for path in &leaves.added {
        next.insert(path.clone(), written_digest(path));
    }
    if leaves.created_object {
        next.insert(OVERRIDES.to_string(), written_digest(OVERRIDES));
    }
    if leaves.created_attribution {
        next.insert(ATTRIBUTION.to_string(), written_digest(ATTRIBUTION));
    }
    if leaves.created_env {
        next.insert(ENV.to_string(), written_digest(ENV));
    }
    next
}

/// What the app writes into the file at `dest`. `owned` is what the record owns (see
/// [`owned_with_legacy`]). Each group is looked at only while its target wants it, or while the
/// app owns one of its values: a group the target does not want loses the app's values.
pub fn plan(dest: &Path, wanted: Wanted, owned: &Owned) -> Outcome {
    let installed = match read(dest) {
        Ok(installed) => installed,
        Err(refusal) => return Outcome::Conflict(refusal_reason(refusal)),
    };
    let file = installed.is_some();
    let mut config = installed.unwrap_or_default();
    let mut leaves = Leaves::default();
    let mut users_attribution = false;
    let owns = |object: &str| {
        owned
            .keys()
            .any(|path| path == object || leaf_name(path, object).is_some())
    };
    if wanted.attribution {
        match classify(&config) {
            Assessment::Missing => add_attribution(&mut config, &mut leaves),
            Assessment::Hidden if owns_attribution(&still_owned(&config, owned)) => {}
            Assessment::UnexpectedType => {
                return Outcome::Conflict(UNEXPECTED_TYPE_REASON.to_string());
            }
            _ => users_attribution = true,
        }
    } else if owns(ATTRIBUTION) {
        // An `attribution` the user replaced (`false`, ...) holds none of the app's values.
        let owned = still_owned(&config, owned);
        leaves.dropped_attribution = remove_owned(
            &mut config,
            ATTRIBUTION,
            &MANAGED_KEYS,
            &owned,
            &mut leaves.removed,
        );
    }
    if wanted.overrides || owns(OVERRIDES) {
        match config.get(OVERRIDES) {
            None | Some(Value::Object(_)) => {}
            Some(_) => return Outcome::Conflict(OVERRIDES_TYPE_REASON.to_string()),
        }
        let owned = still_owned(&config, owned);
        let mut obsolete = RETIRED_OVERRIDES.to_vec();
        if wanted.overrides {
            add_overrides(&mut config, &mut leaves);
        } else {
            obsolete.extend(ON_REQUEST_SKILLS);
        }
        leaves.dropped_object = remove_owned(
            &mut config,
            OVERRIDES,
            &obsolete,
            &owned,
            &mut leaves.removed,
        );
    }
    if wanted.code_mode || owns(ENV) {
        match config.get(ENV) {
            None | Some(Value::Object(_)) => {}
            Some(_) => return Outcome::Conflict(ENV_TYPE_REASON.to_string()),
        }
        if wanted.code_mode {
            if !config.contains_key(ENV) {
                config.insert(ENV.to_string(), Value::Object(Map::new()));
                leaves.created_env = true;
            }
            if let Some(Value::Object(env)) = config.get_mut(ENV) {
                if !env.contains_key(CODE_MODE_KEY) {
                    env.insert(CODE_MODE_KEY.to_string(), code_mode_value());
                    leaves.added.push(format!("{ENV}.{CODE_MODE_KEY}"));
                }
            }
        } else {
            let owned = still_owned(&config, owned);
            leaves.dropped_env = remove_owned(
                &mut config,
                ENV,
                &[CODE_MODE_KEY],
                &owned,
                &mut leaves.removed,
            );
        }
    }
    if leaves.is_empty() {
        return if users_attribution {
            Outcome::UsersAttribution
        } else {
            Outcome::Current { file }
        };
    }
    let expected_installed_digest = if file {
        match crate::stable_digest::file(dest) {
            Ok(digest) => digest,
            Err(_) => return Outcome::Conflict(refusal_reason(Refusal::Unreadable)),
        }
    } else {
        crate::stable_digest::ABSENT.to_string()
    };
    match render(config) {
        Ok(content) => Outcome::Write {
            leaves,
            content,
            expected_installed_digest,
        },
        Err(_) => Outcome::Conflict(refusal_reason(Refusal::Unreadable)),
    }
}

fn add_attribution(config: &mut Map<String, Value>, leaves: &mut Leaves) {
    let managed = managed_values();
    match config.get_mut(ATTRIBUTION) {
        Some(Value::Object(attribution)) => {
            for (key, value) in managed {
                attribution.insert(key, value);
            }
        }
        _ => {
            config.insert(ATTRIBUTION.to_string(), Value::Object(managed));
            leaves.created_attribution = true;
        }
    }
    leaves.attribution = true;
    leaves.added.extend(attribution_paths());
}

/// Adds the override of every skill whose key is absent; a key that is there is the user's.
fn add_overrides(config: &mut Map<String, Value>, leaves: &mut Leaves) {
    if !config.contains_key(OVERRIDES) {
        config.insert(OVERRIDES.to_string(), Value::Object(Map::new()));
        leaves.created_object = true;
    }
    let Some(Value::Object(overrides)) = config.get_mut(OVERRIDES) else {
        return;
    };
    for name in ON_REQUEST_SKILLS {
        if !overrides.contains_key(name) {
            overrides.insert(name.to_string(), Value::String(OVERRIDE_VALUE.to_string()));
            leaves.added.push(override_path(name));
        }
    }
    if leaves.created_object && leaves.added.is_empty() {
        config.shift_remove(OVERRIDES);
        leaves.created_object = false;
    }
}

/// Removes the owned leaves `names` of the `object` key (`owned` holds only those still as the
/// app wrote them), adding their paths to `removed`, and with them the object when the app created
/// it and nothing is left in it: then it returns `true`. An object the user emptied by hand stays:
/// a write never only drops it.
fn remove_owned(
    config: &mut Map<String, Value>,
    object: &str,
    names: &[&str],
    owned: &Owned,
    removed: &mut Vec<String>,
) -> bool {
    let Some(Value::Object(values)) = config.get_mut(object) else {
        return false;
    };
    let before = removed.len();
    for name in names {
        let path = format!("{object}.{name}");
        if owned.contains_key(&path) {
            values.shift_remove(*name);
            removed.push(path);
        }
    }
    if values.is_empty() && owned.contains_key(object) && removed.len() > before {
        config.shift_remove(object);
        return true;
    }
    false
}

/// The name of a leaf path under `object` (`skillOverrides.retro` is `retro`).
fn leaf_name<'a>(path: &'a str, object: &str) -> Option<&'a str> {
    path.strip_prefix(object)?.strip_prefix('.')
}

/// Whether undoing the write that changed `leaves` still has something to do under `object` in
/// `current`: a leaf it added that still holds `ours`, or a leaf it removed that is still absent.
fn restore_pending(
    current: &Map<String, Value>,
    leaves: &Leaves,
    object: &str,
    ours: &Value,
) -> bool {
    let values = current.get(object).and_then(Value::as_object);
    let names = |paths: &'_ [String]| -> Vec<String> {
        paths
            .iter()
            .filter_map(|path| leaf_name(path, object).map(str::to_string))
            .collect()
    };
    let leaf = |name: &String| values.and_then(|values| values.get(name));
    names(&leaves.added)
        .iter()
        .any(|name| leaf(name) == Some(ours))
        || names(&leaves.removed)
            .iter()
            .any(|name| leaf(name).is_none())
}

/// The paths an undo of the write that changed `leaves` puts back into `installed` as it is now
/// (see [`restore_group`]): each leaf the write removed that is absent, and each object the write
/// took away that is absent. A value or an object the user wrote there since is theirs and is
/// not among them. A file that cannot be read gives none.
pub fn put_back_by_undo(installed: &Path, leaves: &Leaves) -> Vec<String> {
    let Ok(current) = read(installed) else {
        return Vec::new();
    };
    let current = current.unwrap_or_default();
    let mut paths: Vec<String> = leaves
        .removed
        .iter()
        .filter(|path| {
            path.split_once('.').is_some_and(|(object, name)| {
                current
                    .get(object)
                    .and_then(|values| values.get(name))
                    .is_none()
            })
        })
        .cloned()
        .collect();
    for (dropped, object) in [
        (leaves.dropped_object, OVERRIDES),
        (leaves.dropped_attribution, ATTRIBUTION),
        (leaves.dropped_env, ENV),
    ] {
        if dropped && !current.contains_key(object) {
            paths.push(object.to_string());
        }
    }
    paths
}

fn override_value() -> Value {
    Value::String(OVERRIDE_VALUE.to_string())
}

fn code_mode_value() -> Value {
    Value::String(CODE_MODE_VALUE.to_string())
}

/// Whether an undo of the write that changed `leaves` still has an override or the Code Mode leaf
/// to put back or take out of the installed file (see [`restore_group`]). A file that cannot be read has none:
/// the attribution digest already tells such a file apart.
pub fn overrides_differ(installed: &Path, leaves: &Leaves) -> bool {
    match read(installed) {
        Ok(current) => {
            let current = current.unwrap_or_default();
            restore_pending(&current, leaves, OVERRIDES, &override_value())
                || restore_pending(&current, leaves, ENV, &code_mode_value())
        }
        Err(_) => false,
    }
}

/// Undoes what the write that changed `leaves` did under `object`, where the file still holds
/// what it left: a leaf it added goes while it still holds `ours`, a leaf it removed comes back
/// while it is still absent. Nothing else is touched, so a value the user added, changed or
/// deleted since stays as they left it. An object the write created (`created`) goes when
/// nothing is left in it; one it removed comes back with its leaves.
fn restore_group(
    current: &mut Map<String, Value>,
    leaves: &Leaves,
    object: &str,
    ours: &Value,
    created: bool,
) -> Result<(), String> {
    if !restore_pending(current, leaves, object, ours) {
        return Ok(());
    }
    if !current.contains_key(object) {
        current.insert(object.to_string(), Value::Object(Map::new()));
    }
    let Some(Value::Object(values)) = current.get_mut(object) else {
        return Err(format!(
            "installed settings.json cannot be restored: {object} has an unexpected type"
        ));
    };
    for name in leaves
        .added
        .iter()
        .filter_map(|path| leaf_name(path, object))
    {
        if values.get(name) == Some(ours) {
            values.shift_remove(name);
        }
    }
    for name in leaves
        .removed
        .iter()
        .filter_map(|path| leaf_name(path, object))
    {
        if !values.contains_key(name) {
            values.insert(name.to_string(), ours.clone());
        }
    }
    if created && values.is_empty() {
        current.shift_remove(object);
    }
    Ok(())
}

fn render(config: Map<String, Value>) -> Result<String, String> {
    serde_json::to_string_pretty(&Value::Object(config))
        .map(|text| text + "\n")
        .map_err(|e| format!("serialize settings.json: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn object(text: &str) -> Map<String, Value> {
        match serde_json::from_str(text).expect("json") {
            Value::Object(map) => map,
            _ => panic!("not an object"),
        }
    }

    fn temp(label: &str) -> PathBuf {
        let n = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aw-claude-settings-unit-{label}-{n}"));
        fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    /// A settings file with the keys a user really keeps there, in an order worth keeping.
    const USER_FILE: &str = r#"{
  "env": {"FOO": "1"},
  "permissions": {"allow": ["Bash(ls)"]},
  "hooks": {"PreToolUse": []},
  "model": "opus"
}
"#;

    #[test]
    fn the_managed_values_are_two_empty_strings() {
        assert_eq!(
            serde_json::to_string(&managed_values()).unwrap(),
            r#"{"commit":"","pr":""}"#
        );
    }

    #[test]
    fn retired_override_requires_proof_and_undo_preserves_user_values() {
        let dir = temp("retired-override");
        let file = dir.join("settings.json");
        let backup = dir.join("before.json");
        let old = r#"{"skillOverrides":{"raise-the-bar":"name-only","mine":"off"}}"#;
        let path = override_path("raise-the-bar");
        let owned = Owned::from([(path.clone(), override_digest())]);
        fs::write(&backup, old).unwrap();
        for overrides in [false, true] {
            let wanted = Wanted {
                overrides,
                ..Wanted::default()
            };
            fs::write(&file, old).unwrap();
            let Outcome::Write {
                leaves, content, ..
            } = plan(&file, wanted, &owned)
            else {
                panic!("expected retirement");
            };
            assert_eq!(leaves.removed.as_slice(), std::slice::from_ref(&path));
            assert!(!content.contains("raise-the-bar"));
            assert!(!owned_after(Some(&owned), &leaves).contains_key(&path));
            fs::write(&file, &content).unwrap();
            let restored = render_restored(&file, &backup, Some(&leaves)).unwrap();
            assert_eq!(object(&restored), object(old));
            for (record, source) in [
                (Owned::new(), old.to_owned()),
                (owned.clone(), old.replace("name-only", "off")),
            ] {
                fs::write(&file, &source).unwrap();
                let after = match plan(&file, wanted, &record) {
                    Outcome::Current { .. } => object(&source),
                    Outcome::Write { content, .. } => object(&content),
                    _ => panic!("expected user values to survive"),
                };
                assert_eq!(
                    after[OVERRIDES]["raise-the-bar"],
                    object(&source)[OVERRIDES]["raise-the-bar"]
                );
            }
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn every_on_request_skill_is_a_bundled_skill() {
        use crate::skill_sources::SourceRoot;
        let bundled = crate::setup_roots::bundled_root().expect("bundle");
        let catalog: Vec<String> = crate::skill_sources::BundleOnly(&bundled)
            .catalog()
            .expect("catalog")
            .into_iter()
            .map(|entry| entry.skill.name)
            .collect();
        for name in ON_REQUEST_SKILLS {
            assert!(catalog.iter().any(|skill| skill == name), "{name}");
        }
    }

    #[test]
    fn config_dir_override_needs_a_non_blank_value() {
        assert!(!config_dir_override_for(None));
        assert!(!config_dir_override_for(Some("")));
        assert!(!config_dir_override_for(Some("  ")));
        assert!(config_dir_override_for(Some("/somewhere")));
        assert!(!config_dir_override());
        let _set = test_override::set();
        assert!(config_dir_override());
    }

    #[test]
    fn classify_tells_the_users_own_choices_from_an_empty_slate() {
        let case = |text: &str| classify(&object(text));
        assert_eq!(case("{}"), Assessment::Missing);
        assert_eq!(case(r#"{"env":{}}"#), Assessment::Missing);
        assert_eq!(case(r#"{"attribution":{}}"#), Assessment::Missing);
        assert_eq!(
            case(r#"{"attribution":{"sessionUrl":true}}"#),
            Assessment::Missing
        );
        assert_eq!(
            case(r#"{"attribution":{"commit":"","pr":""}}"#),
            Assessment::Hidden
        );
        for user_set in [
            r#"{"attribution":{"commit":"","pr":"custom"}}"#,
            r#"{"attribution":{"commit":"Reviewed by me"}}"#,
            r#"{"attribution":{"pr":""}}"#,
            r#"{"attribution":{"commit":null,"pr":""}}"#,
            r#"{"attribution":false}"#,
            r#"{"includeCoAuthoredBy":false}"#,
            r#"{"includeCoAuthoredBy":true,"attribution":{}}"#,
        ] {
            assert_eq!(case(user_set), Assessment::UserSet, "{user_set}");
        }
        for unexpected in [
            r#"{"attribution":true}"#,
            r#"{"attribution":"none"}"#,
            r#"{"attribution":null}"#,
            r#"{"attribution":[]}"#,
            r#"{"attribution":1}"#,
        ] {
            assert_eq!(case(unexpected), Assessment::UnexpectedType, "{unexpected}");
        }
    }

    #[test]
    fn the_projection_holds_the_two_values_and_nothing_else() {
        let projection = |text: &str| serde_json::to_string(&managed_projection(&object(text)));
        assert_eq!(projection(r#"{"env":{"A":"B"}}"#).unwrap(), "{}");
        assert_eq!(
            projection(r#"{"model":"x","attribution":{"pr":"p","sessionUrl":true,"commit":"c"}}"#)
                .unwrap(),
            r#"{"commit":"c","pr":"p"}"#
        );
        assert_eq!(
            projection(r#"{"attribution":false}"#).unwrap(),
            r#"{"attribution":false}"#
        );
    }

    #[test]
    fn a_new_file_holds_the_two_values_only() {
        let dir = temp("create");
        let rendered = render_install(&dir.join("settings.json")).expect("render");
        assert_eq!(
            rendered,
            "{\n  \"attribution\": {\n    \"commit\": \"\",\n    \"pr\": \"\"\n  }\n}\n"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn install_keeps_every_other_key_and_its_place() {
        let dir = temp("keep");
        let dest = dir.join("settings.json");
        fs::write(&dest, USER_FILE).unwrap();
        let rendered = render_install(&dest).expect("render");
        let config = object(&rendered);
        assert_eq!(
            config.keys().map(String::as_str).collect::<Vec<_>>(),
            ["env", "permissions", "hooks", "model", "attribution"]
        );
        let before = object(USER_FILE);
        for (key, value) in &before {
            assert_eq!(config.get(key), Some(value), "{key}");
        }
        assert_eq!(
            config.get("attribution"),
            Some(&Value::Object(managed_values()))
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn install_adds_the_values_to_an_attribution_object_and_keeps_its_other_keys() {
        let dir = temp("object");
        let dest = dir.join("settings.json");
        fs::write(&dest, r#"{"attribution":{"sessionUrl":true},"model":"x"}"#).unwrap();
        let rendered = render_install(&dest).expect("render");
        assert_eq!(
            serde_json::to_string(&object(&rendered)).unwrap(),
            r#"{"attribution":{"sessionUrl":true,"commit":"","pr":""},"model":"x"}"#
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn install_refuses_a_file_that_already_says_how_attribution_is_shown() {
        let dir = temp("user-set");
        let dest = dir.join("settings.json");
        for text in [
            r#"{"attribution":{"commit":"SECRET-MARKER","pr":""}}"#,
            r#"{"attribution":{"commit":"","pr":""}}"#,
            r#"{"attribution":false}"#,
            r#"{"includeCoAuthoredBy":false}"#,
            r#"{"attribution":"SECRET-MARKER"}"#,
        ] {
            fs::write(&dest, text).unwrap();
            let error = render_install(&dest).expect_err(text);
            assert!(!error.contains("SECRET-MARKER"), "{error}");
        }
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_is_not_strict_json_is_refused_without_its_text() {
        let dir = temp("refuse");
        let dest = dir.join("settings.json");
        fs::write(&dest, "{\n  // SECRET-MARKER\n  \"model\": \"x\"\n}\n").unwrap();
        let error = render_install(&dest).expect_err("refused");
        assert!(error.contains("comments"), "{error}");
        assert!(!error.contains("SECRET-MARKER"), "{error}");
        assert_eq!(assess(&dest), Assessment::Refused(Refusal::Comments));
        assert_eq!(
            conflict_reason(&assess(&dest)).as_deref(),
            Some("settings.json: the file has comments; the app edits strict JSON only and writes nothing")
        );
        fs::write(&dest, "[\"SECRET-MARKER\"]").unwrap();
        let error = render_install(&dest).expect_err("refused");
        assert!(!error.contains("SECRET-MARKER"), "{error}");
        fs::write(&dest, "{\"model\":\"SECRET-MARKER\",}").unwrap();
        let error = render_install(&dest).expect_err("refused");
        assert!(!error.contains("SECRET-MARKER"), "{error}");
        fs::write(&dest, b"\xEF\xBB\xBF{}").unwrap();
        assert_eq!(assess(&dest), Assessment::Refused(Refusal::ByteOrderMark));
        fs::write(&dest, b"{\"a\":\"\xFF\"}").unwrap();
        assert_eq!(assess(&dest), Assessment::Refused(Refusal::NotUtf8));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn an_unexpected_attribution_type_is_a_fixed_phrase_without_the_value() {
        let dir = temp("type");
        let dest = dir.join("settings.json");
        fs::write(&dest, r#"{"attribution":"SECRET-MARKER"}"#).unwrap();
        let assessment = assess(&dest);
        assert_eq!(assessment, Assessment::UnexpectedType);
        let reason = conflict_reason(&assessment).expect("reason");
        assert!(!reason.contains("SECRET-MARKER"), "{reason}");
        assert!(reason.contains("unexpected type"), "{reason}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_puts_the_file_back_when_apply_created_the_attribution_object() {
        let dir = temp("restore-created");
        let dest = dir.join("settings.json");
        let backup = dir.join("backup.json");
        fs::write(&backup, USER_FILE).unwrap();
        fs::write(&dest, render_install(&backup).unwrap()).unwrap();
        let restored = render_restored(&dest, &backup, None).expect("restored");
        assert_eq!(object(&restored), object(USER_FILE));
        assert_eq!(
            object(&restored).keys().collect::<Vec<_>>(),
            object(USER_FILE).keys().collect::<Vec<_>>()
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_keeps_the_attribution_object_the_backup_had_and_its_other_keys() {
        let dir = temp("restore-object");
        let dest = dir.join("settings.json");
        let backup = dir.join("backup.json");
        fs::write(
            &backup,
            r#"{"attribution":{"sessionUrl":true},"model":"x"}"#,
        )
        .unwrap();
        fs::write(&dest, render_install(&backup).unwrap()).unwrap();
        let restored = render_restored(&dest, &backup, None).expect("restored");
        assert_eq!(
            serde_json::to_string(&object(&restored)).unwrap(),
            r#"{"attribution":{"sessionUrl":true},"model":"x"}"#
        );
        // An empty object the user had stays an empty object.
        fs::write(&backup, r#"{"attribution":{}}"#).unwrap();
        fs::write(&dest, render_install(&backup).unwrap()).unwrap();
        let restored = render_restored(&dest, &backup, None).expect("restored");
        assert_eq!(
            serde_json::to_string(&object(&restored)).unwrap(),
            r#"{"attribution":{}}"#
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_keeps_what_the_user_changed_after_the_apply() {
        let dir = temp("restore-later");
        let dest = dir.join("settings.json");
        let backup = dir.join("backup.json");
        fs::write(&backup, USER_FILE).unwrap();
        let mut later = object(&render_install(&backup).unwrap());
        later.insert("model".into(), Value::String("sonnet".into()));
        if let Some(Value::Object(attribution)) = later.get_mut("attribution") {
            attribution.insert("sessionUrl".into(), Value::Bool(true));
        }
        fs::write(
            &dest,
            serde_json::to_string_pretty(&Value::Object(later)).unwrap(),
        )
        .unwrap();
        let restored = object(&render_restored(&dest, &backup, None).expect("restored"));
        assert_eq!(restored.get("model"), Some(&Value::String("sonnet".into())));
        assert_eq!(
            restored.get("attribution"),
            Some(&serde_json::json!({"sessionUrl": true})),
            "the key the user added stays, the managed values go"
        );
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn restore_refuses_what_it_cannot_read_without_leaking_it() {
        let dir = temp("restore-refuse");
        let dest = dir.join("settings.json");
        let backup = dir.join("backup.json");
        fs::write(&backup, USER_FILE).unwrap();
        fs::write(&dest, "{\n  // SECRET-MARKER\n}\n").unwrap();
        let error = render_restored(&dest, &backup, None).expect_err("refused");
        assert!(!error.contains("SECRET-MARKER"), "{error}");
        fs::write(&dest, r#"{"attribution":"SECRET-MARKER"}"#).unwrap();
        let error = render_restored(&dest, &backup, None).expect_err("refused");
        assert!(!error.contains("SECRET-MARKER"), "{error}");
        fs::write(&dest, "{}").unwrap();
        fs::write(&backup, "[\"SECRET-MARKER\"]").unwrap();
        let error = render_restored(&dest, &backup, None).expect_err("refused");
        assert!(!error.contains("SECRET-MARKER"), "{error}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn leaves_without_restored_paths_are_written_as_before() {
        let claude = Leaves {
            attribution: true,
            added: vec!["attribution.commit".into(), "skillOverrides.retro".into()],
            removed: vec!["skillOverrides.grill-me".into()],
            created_object: true,
            created_attribution: true,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&claude).unwrap(),
            r#"{"attribution":true,"added":["attribution.commit","skillOverrides.retro"],"removed":["skillOverrides.grill-me"],"created_object":true,"dropped_object":false,"created_attribution":true,"dropped_attribution":false}"#
        );
        let mcp = Leaves {
            removed: vec!["mcpServers.playwright".into()],
            dropped_object: true,
            ..Default::default()
        };
        assert_eq!(
            serde_json::to_string(&mcp).unwrap(),
            r#"{"attribution":false,"added":[],"removed":["mcpServers.playwright"],"created_object":false,"dropped_object":true,"created_attribution":false,"dropped_attribution":false}"#
        );
    }

    #[test]
    fn leaves_of_the_env_group_name_only_the_flags_that_are_set_and_read_back() {
        let leaves = Leaves {
            added: vec!["env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE".into()],
            created_env: true,
            ..Default::default()
        };
        let written = serde_json::to_string(&leaves).unwrap();
        assert_eq!(
            written,
            r#"{"attribution":false,"added":["env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"],"removed":[],"created_object":false,"dropped_object":false,"created_attribution":false,"dropped_attribution":false,"created_env":true}"#
        );
        assert_eq!(serde_json::from_str::<Leaves>(&written).unwrap(), leaves);
        assert!(leaves.touches_code_mode() && !leaves.touches_overrides());
    }

    #[test]
    fn restored_paths_are_additive_and_the_earlier_reader_loses_only_them() {
        // `Leaves` as the version before the restored paths reads and writes it.
        #[derive(Default, serde::Serialize, serde::Deserialize)]
        #[serde(default)]
        struct LeavesBefore {
            attribution: bool,
            added: Vec<String>,
            removed: Vec<String>,
            created_object: bool,
            dropped_object: bool,
            created_attribution: bool,
            dropped_attribution: bool,
        }
        let leaves = Leaves {
            removed: vec!["share".into()],
            restored: vec!["mcp.playwright".into(), "permission".into()],
            ..Default::default()
        };
        let written = serde_json::to_value(&leaves).unwrap();
        assert_eq!(
            written["restored"],
            serde_json::json!(["mcp.playwright", "permission"])
        );
        let earlier: LeavesBefore = serde_json::from_value(written).expect("earlier reader");
        let rewritten: Leaves =
            serde_json::from_value(serde_json::to_value(&earlier).unwrap()).unwrap();
        assert_eq!(
            rewritten,
            Leaves {
                restored: Vec::new(),
                ..leaves
            }
        );
    }
}
