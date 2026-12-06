//! Bundled skill names the user replaced with a pack skill of the same name:
//! `.riggverk/preferred-pack-skills.json` in the data folder.
//!
//! The bundle wins a name collision, so that a pack someone else wrote never replaces a bundled
//! skill by being cloned. An entry here is the user's own choice for one name and one pack: while
//! that pack ships a valid skill of the name, the pack's skill is installed and the bundled one is
//! not. Every other pack that ships the name stays shadowed.
//!
//! The file is a user choice outside any transaction, like `disabled-skills.json`: an undo puts
//! copies back but the choice stays, and uninstall never deletes the file. A file that exists and
//! cannot be used fails closed with the skills surface (see [`crate::skill_sources`]), and nothing
//! here overwrites it.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::artifact_registry::SkillName;

/// File name inside the state folder (see `workspace_layout::state_file`).
pub const PREFERRED_PACK_SKILLS_FILE: &str = "preferred-pack-skills.json";
const SCHEMA_VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Most names one workspace can replace; a bigger file is unusable.
pub const MAX_ENTRIES: usize = 256;

/// Why a `preferred-pack-skills.json` that is in the way cannot be used.
pub const UNUSABLE: &str = "preferred-pack-skills.json cannot be read; fix or remove it";
pub const FOREIGN: &str =
    "preferred-pack-skills.json was written by another version of Riggverk; update the app or move the file away";

/// Both fields are required: a file without the map must not read as "nothing replaced".
#[derive(Debug, Serialize, Deserialize)]
struct PreferredDocument {
    schema_version: u32,
    /// Skill name to the pack whose skill of that name is used.
    prefer: BTreeMap<String, String>,
}

enum Stored {
    Absent,
    Usable(BTreeMap<String, String>),
    /// Valid JSON of another schema version: written by another version of the app.
    Foreign,
    /// Unreadable, oversized, not a regular file, behind a link, not JSON, too many entries, or a
    /// name that is no skill name or no pack name.
    Unusable,
}

fn path_of(workspace_root: &Path) -> PathBuf {
    crate::workspace_layout::state_file(workspace_root, PREFERRED_PACK_SKILLS_FILE)
}

fn read_stored(workspace_root: &Path) -> Stored {
    let path = path_of(workspace_root);
    if crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, "preferred skills")
        .is_err()
        || crate::path_safety::reject_symlink(&path, "preferred skills").is_err()
    {
        return Stored::Unusable;
    }
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Stored::Absent,
        Err(_) => return Stored::Unusable,
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Stored::Unusable;
    }
    let Some(document) = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<PreferredDocument>(&raw).ok())
    else {
        return Stored::Unusable;
    };
    if document.schema_version != SCHEMA_VERSION {
        return Stored::Foreign;
    }
    if document.prefer.len() > MAX_ENTRIES
        || document.prefer.iter().any(|(name, pack)| {
            SkillName::new(name.as_str()).is_none() || !crate::skill_sources::valid_pack_name(pack)
        })
    {
        return Stored::Unusable;
    }
    Stored::Usable(document.prefer)
}

/// Skill name to preferred pack. No file is no choice; a file that cannot be used is an error with
/// a fixed phrase that quotes nothing of it.
pub fn load(workspace_root: &Path) -> Result<BTreeMap<String, String>, String> {
    match read_stored(workspace_root) {
        Stored::Absent => Ok(BTreeMap::new()),
        Stored::Usable(prefer) => Ok(prefer),
        Stored::Foreign => Err(FOREIGN.to_string()),
        Stored::Unusable => Err(UNUSABLE.to_string()),
    }
}

fn write(
    workspace_root: &Path,
    before: &BTreeMap<String, String>,
    after: BTreeMap<String, String>,
) -> Result<(), String> {
    if after == *before {
        return Ok(());
    }
    if after.len() > MAX_ENTRIES {
        return Err(format!("at most {MAX_ENTRIES} skills can be replaced"));
    }
    let document = PreferredDocument {
        schema_version: SCHEMA_VERSION,
        prefer: after,
    };
    let raw = serde_json::to_vec_pretty(&document)
        .map_err(|error| format!("serialize preferred skills: {error}"))?;
    if raw.len() as u64 > MAX_FILE_BYTES {
        return Err("the preferred skills would not fit in the file".to_string());
    }
    crate::managed_state::ensure_data_folder(workspace_root)?;
    crate::safe_filesystem::write_regular_file_atomic(
        &path_of(workspace_root),
        &raw,
        workspace_root,
    )
    .map_err(|error| format!("write preferred skills: {error}"))
}

/// Uses the skill `name` of `pack` in place of the bundled one (`Some`), or the bundled one again
/// (`None`). Writes only `preferred-pack-skills.json`, and nothing when it would not change.
/// Refuses a file it cannot use. Whether the pack ships such a skill is the caller's to check.
pub fn set(workspace_root: &Path, name: &str, pack: Option<&str>) -> Result<(), String> {
    if SkillName::new(name).is_none() {
        return Err(format!("not a skill name: {name:?}"));
    }
    if let Some(pack) = pack.filter(|pack| !crate::skill_sources::valid_pack_name(pack)) {
        return Err(format!("not a pack name: {pack:?}"));
    }
    let before = load(workspace_root)?;
    let mut after = before.clone();
    match pack {
        Some(pack) => {
            after.insert(name.to_string(), pack.to_string());
        }
        None => {
            after.remove(name);
        }
    }
    write(workspace_root, &before, after)
}

/// Drops every choice that names `pack`: a pack the user forgot keeps no claim, so a later folder
/// of the same name inherits nothing. A file that cannot be used is left as it is.
pub fn drop_pack(workspace_root: &Path, pack: &str) -> Result<(), String> {
    let Ok(before) = load(workspace_root) else {
        return Ok(());
    };
    let mut after = before.clone();
    after.retain(|_, preferred| preferred != pack);
    write(workspace_root, &before, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "aw-preferred-unit-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("temp dir");
        dir.canonicalize().expect("canonical temp dir")
    }

    fn write_raw(ws: &Path, raw: &str) {
        let path = path_of(ws);
        fs::create_dir_all(path.parent().expect("parent")).expect("state dir");
        fs::write(path, raw).expect("write");
    }

    #[test]
    fn absent_file_is_no_choice_and_set_round_trips() {
        let ws = temp("round");
        assert!(load(&ws).expect("load").is_empty());
        set(&ws, "tdd", Some("team")).expect("set");
        set(&ws, "diagnose", Some("mine")).expect("set");
        assert_eq!(
            load(&ws).expect("load"),
            BTreeMap::from([
                ("diagnose".to_string(), "mine".to_string()),
                ("tdd".to_string(), "team".to_string()),
            ])
        );
        let bytes = fs::read(path_of(&ws)).expect("file");
        set(&ws, "tdd", Some("team")).expect("unchanged");
        assert_eq!(fs::read(path_of(&ws)).expect("file"), bytes);
        set(&ws, "tdd", None).expect("unset");
        drop_pack(&ws, "mine").expect("drop");
        assert!(load(&ws).expect("load").is_empty());
        let _ = fs::remove_dir_all(ws);
    }

    #[test]
    fn unusable_or_foreign_is_an_error_and_set_refuses_it() {
        let ws = temp("unusable");
        for (raw, phrase) in [
            ("not json", UNUSABLE),
            (r#"{"schema_version":1}"#, UNUSABLE),
            (
                r#"{"schema_version":1,"prefer":{"Bad Name":"team"}}"#,
                UNUSABLE,
            ),
            (r#"{"schema_version":1,"prefer":{"tdd":"../x"}}"#, UNUSABLE),
            (r#"{"schema_version":2,"prefer":{}}"#, FOREIGN),
        ] {
            write_raw(&ws, raw);
            assert_eq!(load(&ws).expect_err("unusable"), phrase, "{raw}");
            assert_eq!(set(&ws, "tdd", Some("team")).expect_err("refused"), phrase);
            assert_eq!(fs::read_to_string(path_of(&ws)).expect("file"), raw);
            // Forgetting a pack never fails on it and never rewrites it.
            drop_pack(&ws, "team").expect("left alone");
            assert_eq!(fs::read_to_string(path_of(&ws)).expect("file"), raw);
        }
        let _ = fs::remove_dir_all(ws);
    }

    #[test]
    fn names_are_checked_before_anything_is_written() {
        let ws = temp("names");
        assert!(set(&ws, "Not A Name", Some("team")).is_err());
        assert!(set(&ws, "tdd", Some("../team")).is_err());
        assert!(!path_of(&ws).exists());
        let _ = fs::remove_dir_all(ws);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_the_way_is_unusable_and_is_not_followed() {
        let ws = temp("link");
        let target = ws.join("elsewhere.json");
        fs::write(&target, r#"{"schema_version":1,"prefer":{}}"#).expect("target");
        let path = path_of(&ws);
        fs::create_dir_all(path.parent().expect("parent")).expect("state dir");
        std::os::unix::fs::symlink(&target, &path).expect("link");
        assert_eq!(load(&ws).expect_err("unusable"), UNUSABLE);
        assert!(set(&ws, "tdd", Some("team")).is_err());
        assert_eq!(
            fs::read_to_string(&target).expect("target"),
            r#"{"schema_version":1,"prefer":{}}"#
        );
        let _ = fs::remove_dir_all(ws);
    }
}
