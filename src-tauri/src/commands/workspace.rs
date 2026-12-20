use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use super::process::{open_path, ActionResult};
use crate::agent_targets;
use crate::path_utils::{
    default_installed_workspace_path, is_legacy_default_workspace_path,
    normalize_user_workspace_path,
};
use crate::settings;
use crate::workspace_layout;

/// The app's own state in a data folder: the workspace marker and the ownership records, under the
/// current and the earlier state folder. A saved custom folder is recognised by them. Validity never
/// reads bundled copies, so removing those copies cannot invalidate a folder or drop a saved one
/// from the settings.
pub(crate) const DATA_FOLDER_STATE_FILES: &[&str] = &[
    super::retired_workspace_files::LEGACY_MARKER_REL,
    crate::managed_state::LEGACY_MANAGED_STATE_REL,
    // The marker an earlier release wrote travels with the state folder when it is renamed.
    ".riggverk/workspace.json",
    crate::managed_state::MANAGED_STATE_REL,
];

pub(crate) const NO_WORKSPACE_SELECTED: &str = "no workspace selected";

/// Prefix of every unusable-folder error; the UI keeps quiet about reads that fail with it.
const INVALID_WORKSPACE_PATH: &str = "invalid workspace path";

/// Where the data folder path came from; it decides what makes the folder usable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DataFolderOrigin {
    /// `RIGGVERK_WORKSPACE_PATH` or its alias (development and tests): an existing folder.
    Env,
    /// A custom folder saved in the settings: an existing folder holding the app's state.
    Saved,
    /// `~/.config/riggverk`, or the earlier default folder while that is the only one: absent on a
    /// fresh profile until the first write creates it.
    Default,
}

/// Env override, a usable saved custom folder, or the default path.
fn resolve_data_folder(settings: &settings::AppSettings) -> Option<(PathBuf, DataFolderOrigin)> {
    if let Some(path) = crate::env_overrides::workspace_path_override() {
        return Some((PathBuf::from(path), DataFolderOrigin::Env));
    }
    if let Some(ref custom) = settings.workspace_path {
        if !is_legacy_default_workspace_path(custom) {
            if let Some(normalized) = normalize_user_workspace_path(custom) {
                if persisted_workspace_path_is_valid(&normalized) {
                    return Some((PathBuf::from(normalized), DataFolderOrigin::Saved));
                }
            }
        }
    }
    workspace_layout::default_workspace_to_read()
        .ok()
        .map(|path| (path, DataFolderOrigin::Default))
}

/// Resolved data folder path: env override, usable saved custom folder, or the default path.
pub(crate) fn configured_workspace_path(settings: &settings::AppSettings) -> Option<PathBuf> {
    resolve_data_folder(settings).map(|(path, _)| path)
}

fn holds_app_state(folder: &Path) -> bool {
    DATA_FOLDER_STATE_FILES
        .iter()
        .any(|rel| folder.join(rel).is_file())
}

/// Why `path` is not a usable data folder, or `None`: its shape ([`data_folder_shape_problem`]),
/// then whether only the user can change it ([`data_folder_trust_problem`]).
fn data_folder_problem(path: &Path, origin: DataFolderOrigin) -> Option<String> {
    data_folder_shape_problem(path, origin).or_else(|| data_folder_trust_problem(path))
}

/// Why the data folder at `path` could be changed by someone other than the user, or `None`. An
/// existing folder must belong to the user and be writable by the user only; for a missing one
/// (a fresh profile) only the folders above it are checked.
fn data_folder_trust_problem(path: &Path) -> Option<String> {
    let checked = if fs::symlink_metadata(path).is_ok() {
        crate::path_safety::check_private_folder(path, "data folder")
    } else {
        crate::path_safety::check_folders_above(path, "data folder")
    };
    checked.err()
}

/// Why `path` is not a usable data folder as a folder, or `None`. It looks at the folder itself
/// and, for a saved custom folder, at its state folder: never at bundled copies. Ownership and
/// permissions play no part, so a saved folder others can write stays saved and is refused with
/// its reason instead of being dropped as stale.
fn data_folder_shape_problem(path: &Path, origin: DataFolderOrigin) -> Option<String> {
    if !path.is_absolute() {
        return Some("not an absolute path".to_string());
    }
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() => Some("the folder is a symlink".to_string()),
        Ok(meta) if !meta.is_dir() => Some("not a folder".to_string()),
        Ok(_) if origin == DataFolderOrigin::Saved && !holds_app_state(path) => {
            Some("missing the state folder with workspace.json or managed-state.json".to_string())
        }
        Ok(_) => None,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            (origin != DataFolderOrigin::Default).then(|| "folder not found".to_string())
        }
        Err(e) => Some(format!("cannot inspect the folder: {e}")),
    }
}

/// The data folder when it is usable. An existing folder resolves as before (parent links
/// included); an absent default folder (a fresh profile) is returned as it is.
fn validate_data_folder(path: PathBuf, origin: DataFolderOrigin) -> Result<PathBuf, String> {
    if let Some(problem) = data_folder_problem(&path, origin) {
        return Err(format!(
            "{INVALID_WORKSPACE_PATH}: not a usable workspace folder ({problem})"
        ));
    }
    Ok(path.canonicalize().unwrap_or(path))
}

/// The usable data folder, which does not exist yet on a fresh profile. Only reads: nothing here
/// creates the folder.
pub(super) fn workspace_root() -> Result<PathBuf, String> {
    let settings = settings::load();
    let (path, origin) =
        resolve_data_folder(&settings).ok_or_else(|| NO_WORKSPACE_SELECTED.to_string())?;
    validate_data_folder(path, origin)
}

/// Where a setup reads or writes the data folder, and where that came from.
fn setup_target(settings: &settings::AppSettings) -> Result<(PathBuf, DataFolderOrigin), String> {
    let (path, origin) = match resolve_data_folder(settings) {
        Some(resolved) => resolved,
        None => (
            default_installed_workspace_path()?,
            DataFolderOrigin::Default,
        ),
    };
    if !path.is_absolute() {
        return Err(format!(
            "setup workspace target must be absolute: {}",
            path.display()
        ));
    }
    crate::path_safety::reject_symlink(&path, "setup workspace target")?;
    if let Some(problem) = data_folder_trust_problem(&path) {
        return Err(problem);
    }
    Ok((path, origin))
}

/// The data folder a setup reads. Reads only: on an install made under the earlier names this is
/// the earlier folder, in place.
pub(super) fn setup_workspace_target_path() -> Result<PathBuf, String> {
    setup_target(&settings::load()).map(|(path, _)| path)
}

/// The data folder a setup is about to write. Takes the first-mutation step of the layout
/// migration (see `workspace_layout`): the earlier default folder is renamed to the current name
/// and the earlier state folder inside it too. Call it right after taking the mutation lock and
/// before any write. A step that cannot be taken leaves the earlier layout in use and is reported
/// in the diagnostics.
pub(super) fn workspace_target_for_write() -> Result<PathBuf, String> {
    let (mut path, origin) = setup_target(&settings::load())?;
    // The bundle is read-only. A data folder that is the bundle (or inside it) is never renamed
    // into; the install refuses it later, as it always did.
    if is_inside_bundle(&path) {
        return Ok(path);
    }
    if origin == DataFolderOrigin::Default {
        path = workspace_layout::migrate_default_workspace(&path);
    }
    workspace_layout::migrate_state_dir(&path);
    Ok(path)
}

fn is_inside_bundle(path: &Path) -> bool {
    let Ok(bundle) = crate::setup_roots::bundled_root() else {
        return false;
    };
    let canonical = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    canonical(path).starts_with(canonical(&bundle))
}

/// Like [`workspace_root`], for a write: takes the first-mutation step first.
pub(super) fn workspace_root_for_write() -> Result<PathBuf, String> {
    workspace_target_for_write()?;
    workspace_root()
}

/// Returns true when a saved custom path is a real folder holding the app's state.
pub(crate) fn persisted_workspace_path_is_valid(path: &str) -> bool {
    data_folder_shape_problem(Path::new(path), DataFolderOrigin::Saved).is_none()
}

/// Clear a saved custom path that is gone or no longer holds the app's state. Bundled copies
/// play no part: deleting them from the folder never clears it.
pub(crate) fn scrub_stale_workspace_path(settings: &mut settings::AppSettings) -> bool {
    let Some(path) = settings.workspace_path.clone() else {
        return false;
    };
    if is_legacy_default_workspace_path(&path) {
        settings.workspace_path = None;
        return true;
    }
    if persisted_workspace_path_is_valid(&path) {
        return false;
    }
    settings.workspace_path = None;
    true
}

pub(super) fn path_arg(path: &Path) -> Result<String, String> {
    crate::shell_runtime::path_arg_for_native_process(path)
}

#[derive(Serialize)]
pub struct WorkspaceDiagnostics {
    candidate_path: String,
    resolved_path: Option<String>,
    valid: bool,
    error: Option<String>,
    /// Moves of the earlier layout that were not done, and earlier folders left next to the
    /// current ones.
    layout_notes: Vec<String>,
    enabled_rule_targets: usize,
    total_rule_targets: usize,
    enabled_config_targets: usize,
    total_config_targets: usize,
    backup_root: String,
    backup_root_exists: bool,
}

fn workspace_diagnostics_for_unconfigured(
    settings: &settings::AppSettings,
) -> WorkspaceDiagnostics {
    let enabled = &settings.enabled_target_ids;
    let total_rules = agent_targets::rule_targets().len();
    let total_configs = agent_targets::config_targets().len();
    let enabled_rules = agent_targets::rule_targets()
        .iter()
        .filter(|t| enabled.contains(&t.id.to_string()))
        .count();
    let enabled_configs = agent_targets::config_targets()
        .iter()
        .filter(|t| enabled.contains(&t.id.to_string()))
        .count();
    let (backup_root, backup_root_exists) = match super::backups::backup_root() {
        Ok(path) => {
            let exists = path.exists();
            (path.to_string_lossy().into_owned(), exists)
        }
        Err(_) => (String::new(), false),
    };

    WorkspaceDiagnostics {
        candidate_path: String::new(),
        resolved_path: None,
        valid: false,
        error: Some(NO_WORKSPACE_SELECTED.into()),
        layout_notes: workspace_layout::layout_notes(None),
        enabled_rule_targets: enabled_rules,
        total_rule_targets: total_rules,
        enabled_config_targets: enabled_configs,
        total_config_targets: total_configs,
        backup_root,
        backup_root_exists,
    }
}

#[tauri::command(async)]
pub fn get_workspace_diagnostics() -> Result<WorkspaceDiagnostics, String> {
    let settings = settings::load();
    let Some((candidate, origin)) = resolve_data_folder(&settings) else {
        return Ok(workspace_diagnostics_for_unconfigured(&settings));
    };
    let candidate_str = candidate.to_string_lossy().into_owned();

    // `valid` means the data folder is usable: an absent default folder is a fresh profile.
    let (valid, resolved_path, error) = match validate_data_folder(candidate.clone(), origin) {
        Ok(folder) => (true, Some(folder.to_string_lossy().into_owned()), None),
        Err(_) => (false, None, data_folder_problem(&candidate, origin)),
    };

    let enabled = &settings.enabled_target_ids;
    let total_rules = agent_targets::rule_targets().len();
    let total_configs = agent_targets::config_targets().len();
    let enabled_rules = agent_targets::rule_targets()
        .iter()
        .filter(|t| enabled.contains(&t.id.to_string()))
        .count();
    let enabled_configs = agent_targets::config_targets()
        .iter()
        .filter(|t| enabled.contains(&t.id.to_string()))
        .count();

    let (backup_root, backup_root_exists) = match super::backups::backup_root() {
        Ok(path) => {
            let exists = path.exists();
            (path.to_string_lossy().into_owned(), exists)
        }
        Err(_) => (String::new(), false),
    };

    Ok(WorkspaceDiagnostics {
        candidate_path: candidate_str,
        layout_notes: workspace_layout::layout_notes(Some(&candidate)),
        resolved_path,
        valid,
        error,
        enabled_rule_targets: enabled_rules,
        total_rule_targets: total_rules,
        enabled_config_targets: enabled_configs,
        total_config_targets: total_configs,
        backup_root,
        backup_root_exists,
    })
}

/// `RIGGVERK_WORKSPACE_PATH` (or its alias) wins over any saved workspace (see
/// `configured_workspace_path`), so a reset of the saved workspace would silently not take effect
/// while it is set.
fn ensure_no_workspace_env_override() -> Result<(), String> {
    if let Some((variable, _)) = crate::env_overrides::workspace_path_override_var() {
        return Err(format!(
            "{variable} is set and overrides the saved workspace; unset it to reset the workspace"
        ));
    }
    Ok(())
}

/// Back to the default workspace (`~/.config/riggverk`): no custom path saved. The app no
/// longer sets a custom folder; this only drops one saved by an earlier version. The ownership
/// records stay in the old folder.
// Async: the mutation lock waits for a running apply, which must not block the main thread.
#[tauri::command(async)]
pub fn reset_active_workspace_path() -> Result<settings::AppSettings, String> {
    // An apply resolves the workspace folder more than once: it must not change under it.
    let _mutation = crate::mutation_lock::acquire()?;
    ensure_no_workspace_env_override()?;
    settings::mutate_settings(|current| {
        if current.workspace_path.is_none() {
            return Ok(settings::MutationOutcome::Unchanged);
        }
        current.workspace_path = None;
        Ok(settings::MutationOutcome::Changed)
    })
}

/// Opens the data folder. On a fresh profile it does not exist yet: the first install or
/// personal doc creates it, never this command.
#[tauri::command]
pub fn open_default_workspace_folder() -> Result<ActionResult, String> {
    let path = workspace_root()?;
    if !path.is_dir() {
        return Err(format!(
            "workspace folder not created yet: {} (the first install or personal doc creates it)",
            path.display()
        ));
    }
    let path_str = path_arg(&path)?;
    let (success, stdout, stderr, code) = open_path(&path_str, &path);
    Ok(ActionResult::new(
        success,
        "open_default_workspace_folder",
        stdout,
        stderr,
        code,
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        configured_workspace_path, default_installed_workspace_path, get_workspace_diagnostics,
        open_default_workspace_folder, persisted_workspace_path_is_valid,
        reset_active_workspace_path, scrub_stale_workspace_path, setup_workspace_target_path,
        workspace_diagnostics_for_unconfigured, workspace_root, NO_WORKSPACE_SELECTED,
    };
    use crate::managed_state::{managed_state_path, read_managed_state};
    use crate::settings::{AppSettings, MutationOutcome};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock before unix epoch")
            .as_nanos();
        std::env::temp_dir().join(format!("riggverk-{name}-{nonce}"))
    }

    fn mkdir(root: &Path, rel: &str) {
        crate::test_env::create_dir_all(root.join(rel)).expect("create dir");
    }

    fn write_file(root: &Path, rel: &str, content: &str) {
        if let Some(parent) = root.join(rel).parent() {
            crate::test_env::create_dir_all(parent).expect("create parent dirs");
        }
        fs::write(root.join(rel), content).expect("write file");
    }

    fn cleanup(root: &PathBuf) {
        let _ = fs::remove_dir_all(root);
    }

    /// A folder the app has used: the workspace marker, nothing else.
    fn setup_used_folder(name: &str) -> PathBuf {
        let root = temp_root(name);
        write_file(
            &root,
            crate::commands::retired_workspace_files::LEGACY_MARKER_REL,
            "{}",
        );
        root
    }

    fn canonical_string(path: &Path) -> String {
        path.canonicalize()
            .expect("canonical path")
            .to_string_lossy()
            .into_owned()
    }

    #[cfg(unix)]
    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(path).expect("metadata").permissions().mode() & 0o777
    }

    fn entries(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(folder)
            .expect("read folder")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    /// Runs `test` with HOME, the settings file and the backups under a temp dir and no
    /// workspace or backup variable (aliases included), so nothing touches the real profile.
    fn with_isolated_settings<F: FnOnce(&Path)>(name: &str, test: F) {
        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::isolate_data_location_env();
        let home = temp_root(name);
        crate::test_env::create_dir_all(&home).expect("create temp home");
        crate::test_env::set_test_user_dirs(&home);
        unsafe { std::env::set_var("RIGGVERK_BACKUP_DIR", home.join("backups")) };
        test(&home);
        cleanup(&home);
    }

    fn save_workspace_path(path: &str) {
        let path = path.to_string();
        crate::settings::mutate_settings(move |current| {
            current.workspace_path = Some(path);
            Ok(MutationOutcome::Changed)
        })
        .expect("save workspace path");
    }

    /// Preview, then apply with the preview's token, as the review does.
    fn install(surfaces: &[&str]) {
        let surfaces: Vec<String> = surfaces.iter().map(|s| s.to_string()).collect();
        let plan = crate::commands::preview_setup(surfaces.clone()).expect("preview");
        let result = crate::commands::apply_setup(
            surfaces,
            true,
            plan.plan_fingerprint.clone(),
            plan.preview_token.clone(),
        )
        .expect("apply");
        assert!(result.success, "apply: {}", result.message);
    }

    #[test]
    fn absent_default_data_folder_is_valid() {
        with_isolated_settings("absent-default-home", |_| {
            let default = default_installed_workspace_path().expect("default path");
            assert!(!default.exists());

            assert_eq!(workspace_root().expect("fresh profile"), default);
            let diagnostics = get_workspace_diagnostics().expect("diagnostics");
            assert!(diagnostics.valid, "{:?}", diagnostics.error);
            assert_eq!(diagnostics.error, None);
            assert_eq!(
                diagnostics.resolved_path.as_deref(),
                Some(default.to_string_lossy().as_ref())
            );
            assert!(
                !default.exists(),
                "reading validity must not create the folder"
            );

            // An empty default folder needs no bundled copies either.
            mkdir(&default, "");
            assert!(get_workspace_diagnostics().expect("diagnostics").valid);

            fs::remove_dir(&default).expect("remove folder");
            fs::write(&default, "x").expect("file in place of the folder");
            let diagnostics = get_workspace_diagnostics().expect("diagnostics");
            assert!(!diagnostics.valid);
            assert_eq!(diagnostics.error.as_deref(), Some("not a folder"));
            let error = workspace_root().expect_err("a file is not a data folder");
            assert!(error.contains("invalid workspace path"), "{error}");
        });
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_data_folder_is_invalid() {
        with_isolated_settings("symlinked-folder-home", |home| {
            let real = home.join("real-folder");
            write_file(&real, ".riggverk/managed-state.json", "{}");
            let default = default_installed_workspace_path().expect("default path");
            std::os::unix::fs::symlink(&real, &default).expect("link the default folder");

            let error = workspace_root().expect_err("a linked default folder is unusable");
            assert!(error.contains("invalid workspace path"), "{error}");
            assert!(error.contains("symlink"), "{error}");
            let diagnostics = get_workspace_diagnostics().expect("diagnostics");
            assert!(!diagnostics.valid);
            assert_eq!(
                diagnostics.error.as_deref(),
                Some("the folder is a symlink")
            );

            let link = home.join("linked-custom");
            std::os::unix::fs::symlink(&real, &link).expect("link a custom folder");
            assert!(!persisted_workspace_path_is_valid(&link.to_string_lossy()));
            assert!(persisted_workspace_path_is_valid(&real.to_string_lossy()));

            unsafe { std::env::set_var("RIGGVERK_WORKSPACE_PATH", &link) };
            let error = workspace_root().expect_err("a linked env folder is unusable");
            assert!(error.contains("symlink"), "{error}");
        });
    }

    #[test]
    fn env_data_folder_must_exist_and_needs_no_bundled_copies() {
        with_isolated_settings("env-folder-home", |home| {
            let folder = home.join("env-folder");
            unsafe { std::env::set_var("RIGGVERK_WORKSPACE_PATH", &folder) };
            let error = workspace_root().expect_err("an env folder that does not exist");
            assert!(error.contains("folder not found"), "{error}");

            mkdir(&folder, "");
            assert_eq!(
                workspace_root().expect("an existing env folder"),
                folder.canonicalize().expect("canonical folder")
            );
        });
    }

    #[cfg(unix)]
    #[test]
    fn data_folder_must_belong_to_the_user_and_not_be_writable_by_others() {
        use std::os::unix::fs::PermissionsExt;
        with_isolated_settings("trusted-folder-home", |home| {
            let folder = home.join("env-folder");
            mkdir(&folder, "");
            fs::set_permissions(home, fs::Permissions::from_mode(0o700)).unwrap();
            unsafe { std::env::set_var("RIGGVERK_WORKSPACE_PATH", &folder) };
            // Writable by its group: refused unless that is the user's private group.
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o775)).unwrap();
            let group = std::os::unix::fs::MetadataExt::gid(&fs::metadata(&folder).unwrap());
            let private = crate::path_safety::user_private_gid() == Some(group);
            assert_eq!(workspace_root().is_ok(), private, "group {group}");
            for mode in [0o777, 0o757] {
                fs::set_permissions(&folder, fs::Permissions::from_mode(mode)).unwrap();
                let error = workspace_root().expect_err("a data folder others can write");
                assert!(
                    error.contains("writable by its group or by everyone"),
                    "{mode:o}: {error}"
                );
                let error =
                    super::workspace_target_for_write().expect_err("the same folder for a write");
                assert!(
                    error.contains("writable by its group or by everyone"),
                    "{error}"
                );
                let diagnostics = get_workspace_diagnostics().expect("diagnostics");
                assert!(!diagnostics.valid);
                assert!(
                    diagnostics
                        .error
                        .as_deref()
                        .is_some_and(|error| error.contains("writable by its group or by everyone")),
                    "{:?}",
                    diagnostics.error
                );
            }
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(
                workspace_root().expect("an owner-only data folder"),
                folder.canonicalize().unwrap()
            );

            fs::set_permissions(home, fs::Permissions::from_mode(0o777)).unwrap();
            let error = workspace_root().expect_err("a folder above it everyone can write");
            assert!(
                error.contains("writable by its group or by everyone"),
                "{error}"
            );
            fs::set_permissions(home, fs::Permissions::from_mode(0o700)).unwrap();
        });
    }

    #[cfg(unix)]
    #[test]
    fn a_saved_folder_others_can_write_is_refused_but_stays_saved() {
        use std::os::unix::fs::PermissionsExt;
        with_isolated_settings("trusted-saved-home", |home| {
            let folder = setup_used_folder("trusted-saved");
            fs::set_permissions(&folder, fs::Permissions::from_mode(0o777)).unwrap();
            let path = folder.to_string_lossy().into_owned();
            // Not a stale path: the user is told what is wrong instead of losing the setting.
            assert!(persisted_workspace_path_is_valid(&path));
            let mut settings = AppSettings {
                workspace_path: Some(path.clone()),
                ..AppSettings::default()
            };
            assert!(!scrub_stale_workspace_path(&mut settings));
            assert_eq!(settings.workspace_path.as_deref(), Some(path.as_str()));
            let _ = home;
            cleanup(&folder);
        });
    }

    #[test]
    fn custom_folder_with_only_managed_state_is_valid_and_kept() {
        with_isolated_settings("state-only-home", |home| {
            let custom = home.join("state-only");
            write_file(&custom, ".riggverk/managed-state.json", "{}");
            let saved = canonical_string(&custom);
            save_workspace_path(&saved);

            let response = crate::commands::get_settings().expect("get_settings");
            assert_eq!(
                response.settings.workspace_path.as_deref(),
                Some(saved.as_str())
            );
            let settings = crate::settings::load();
            assert_eq!(settings.workspace_path.as_deref(), Some(saved.as_str()));
            assert_eq!(
                configured_workspace_path(&settings),
                Some(PathBuf::from(&saved))
            );
            assert!(get_workspace_diagnostics().expect("diagnostics").valid);
        });
    }

    #[test]
    fn custom_folder_without_app_state_is_not_used() {
        with_isolated_settings("no-state-home", |home| {
            let custom = home.join("no-state");
            write_file(&custom, "notes.md", "# mine\n");
            let saved = canonical_string(&custom);
            assert!(!persisted_workspace_path_is_valid(&saved));
            save_workspace_path(&saved);

            assert_eq!(
                configured_workspace_path(&crate::settings::load()),
                Some(default_installed_workspace_path().expect("default path"))
            );
            let response = crate::commands::get_settings().expect("get_settings");
            assert_eq!(response.settings.workspace_path, None);
            assert!(
                custom.join("notes.md").is_file(),
                "the folder itself is left alone"
            );
        });
    }

    /// The hazard the data-folder rule removes: a saved custom folder used to be dropped from the
    /// settings, with its ownership records, as soon as a bundled copy in it went missing.
    #[test]
    fn custom_folder_stays_configured_when_bundled_copies_are_deleted() {
        with_isolated_settings("custom-copies-deleted-home", |home| {
            let custom = home.join("my-workspace");
            unsafe { std::env::set_var("RIGGVERK_WORKSPACE_PATH", &custom) };
            crate::test_env::seed_workspace_copy(&custom);
            install(&["claude_agents"]);
            unsafe { std::env::remove_var("RIGGVERK_WORKSPACE_PATH") };
            let records = read_managed_state(&custom).expect("records after install");
            assert!(records
                .artifacts
                .iter()
                .any(|record| record.surface.as_deref() == Some("claude_agents")));

            // A custom folder saved by an earlier version: the app can no longer choose one.
            let saved = canonical_string(&custom);
            save_workspace_path(&saved);

            // Every bundled copy goes, the workspace marker included; the records stay.
            let raw = fs::read(managed_state_path(&custom)).expect("read records");
            fs::remove_dir_all(&custom).expect("delete the copies");
            crate::test_env::create_dir_all(custom.join(crate::workspace_layout::STATE_DIR))
                .expect("state folder");
            fs::write(managed_state_path(&custom), &raw).expect("restore records");
            assert_eq!(entries(&custom), [".riggverk"]);

            let response = crate::commands::get_settings().expect("get_settings");
            assert_eq!(
                response.settings.workspace_path.as_deref(),
                Some(saved.as_str())
            );
            assert_eq!(
                crate::settings::load().workspace_path.as_deref(),
                Some(saved.as_str())
            );
            let saved_path = PathBuf::from(&saved);
            assert_eq!(
                configured_workspace_path(&crate::settings::load()),
                Some(saved_path.clone())
            );
            assert_eq!(setup_workspace_target_path().expect("target"), saved_path);
            assert!(get_workspace_diagnostics().expect("diagnostics").valid);
            assert_eq!(read_managed_state(&saved_path), Some(records));
        });
    }

    /// The workspace cleanup removes the old copies and keeps what makes a saved custom folder the
    /// app's: the marker and the ownership records. The folder stays configured.
    #[test]
    fn custom_folder_stays_configured_after_the_cleanup() {
        with_isolated_settings("custom-cleanup-home", |home| {
            let custom = home.join("my-workspace");
            crate::test_env::seed_workspace_copy(&custom);
            write_file(&custom, "docs/context/notes.md", "# Notes\n");
            let saved = canonical_string(&custom);
            save_workspace_path(&saved);
            let saved_path = PathBuf::from(&saved);
            assert_eq!(setup_workspace_target_path().expect("target"), saved_path);

            install(&["workspace_bundle"]);

            assert_eq!(
                entries(&custom),
                [".riggverk", "docs"],
                "only the state folder and the personal docs are left"
            );
            assert!(custom.join(".riggverk/workspace.json").is_file());
            assert!(custom.join("docs/context/notes.md").is_file());
            assert!(read_managed_state(&saved_path).is_some());
            let response = crate::commands::get_settings().expect("get_settings");
            assert_eq!(
                response.settings.workspace_path.as_deref(),
                Some(saved.as_str())
            );
            assert_eq!(
                configured_workspace_path(&crate::settings::load()),
                Some(saved_path.clone())
            );
            assert_eq!(setup_workspace_target_path().expect("target"), saved_path);
            assert!(get_workspace_diagnostics().expect("diagnostics").valid);
        });
    }

    #[test]
    fn fresh_profile_installs_a_harness_without_a_workspace_copy() {
        with_isolated_settings("fresh-harness-home", |home| {
            let default = default_installed_workspace_path().expect("default path");
            assert!(!default.exists());

            install(&["claude_agents"]);

            assert!(managed_state_path(&default).is_file());
            assert_eq!(entries(&default), [".riggverk"]);
            #[cfg(unix)]
            assert_eq!(mode(&default), 0o700, "the data folder is owner-only");
            let state = read_managed_state(&default).expect("records");
            assert!(state
                .artifacts
                .iter()
                .any(|record| record.surface.as_deref() == Some("claude_agents")));
            assert!(!state
                .artifacts
                .iter()
                .any(|record| record.identity.starts_with("workspace:file:")));
            assert!(home.join(".claude/agents").is_dir());
        });
    }

    #[test]
    fn first_personal_doc_creates_the_data_folder_owner_only() {
        with_isolated_settings("fresh-doc-home", |_| {
            let default = default_installed_workspace_path().expect("default path");
            assert!(!default.exists());

            crate::commands::create_doc("Notes".into(), "notes".into(), None)
                .expect("create a personal doc");

            assert!(default.join("docs/context/notes.md").is_file());
            #[cfg(unix)]
            assert_eq!(mode(&default), 0o700, "the data folder is owner-only");
        });
    }

    #[test]
    fn launch_reads_never_create_the_data_folder() {
        with_isolated_settings("launch-reads-home", |_| {
            let default = default_installed_workspace_path().expect("default path");
            // What the app reads at launch and on a refresh, and a review; the results do not
            // matter here, only that none of them writes the data folder.
            let _ = crate::commands::get_settings();
            let _ = get_workspace_diagnostics();
            let _ = crate::commands::get_installation_status(Vec::new());
            let _ = crate::commands::list_docs();
            let _ = crate::commands::list_skills();
            let _ = crate::commands::list_rules_files();
            let _ = crate::commands::get_effective_skill_loads(None);
            let _ = crate::commands::get_claude_runtime_health();
            let _ = crate::commands::get_codex_runtime_health();
            let _ = crate::commands::get_cursor_profile_health();
            let _ = crate::commands::list_backups();
            let _ = crate::commands::preview_setup(vec!["claude_agents".to_string()]);
            assert!(
                fs::symlink_metadata(&default).is_err(),
                "a read created {}",
                default.display()
            );
        });
    }

    #[test]
    fn open_folder_reports_a_data_folder_not_created_yet() {
        with_isolated_settings("open-absent-home", |_| {
            let error = open_default_workspace_folder().expect_err("nothing to open yet");
            assert!(error.contains("not created yet"), "{error}");
        });
    }

    #[test]
    fn the_bundle_is_never_a_data_folder_to_rename_into() {
        let bundle = crate::setup_roots::bundled_root().expect("bundle");
        assert!(super::is_inside_bundle(&bundle));
        assert!(super::is_inside_bundle(&bundle.join("docs")));
        assert!(!super::is_inside_bundle(
            &std::env::temp_dir().join("riggverk-not-the-bundle")
        ));
    }

    #[test]
    fn workspace_root_prefers_the_path_override() {
        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        let target = setup_used_folder("root-override");
        std::env::set_var("RIGGVERK_WORKSPACE_PATH", &target);
        let resolved = workspace_root().expect("resolve the env folder");
        assert_eq!(resolved, target.canonicalize().expect("canonical target"));
        cleanup(&target);
    }

    #[test]
    fn configured_workspace_path_ignores_legacy_relative_paths() {
        with_isolated_settings("relative-path-home", |_| {
            let home = crate::test_env::process_home();
            let settings = AppSettings {
                appearance: "dark".into(),
                app_font_size: "medium".into(),
                workspace_path: Some("workspace/local".into()),
                enabled_target_ids: vec![],
                enabled_harness_ids: crate::agent_targets::default_enabled_harness_ids(),
                accent_color: None,
                background_color: None,
                foreground_color: None,
                motion: "full".into(),
                reduce_motion: false,
                landing_view: "start".into(),
                revision: 0,
                target_defaults_version: crate::settings::TARGET_DEFAULTS_VERSION,
                last_seen_version: None,
                base_skill_workspace: None,
                update_check: "ask".into(),
                last_update_check: None,
            };

            let candidate = configured_workspace_path(&settings).expect("canonical fallback");
            assert_eq!(candidate, home.join(".config/riggverk"));
        });
    }

    #[test]
    fn default_settings_use_installed_workspace_candidate() {
        with_isolated_settings("default-candidate-home", |_| {
            let home = crate::test_env::process_home();
            let expected = home.join(".config/riggverk");
            let candidate = configured_workspace_path(&AppSettings::default())
                .expect("canonical default should resolve when HOME is set");
            assert_eq!(candidate, expected);
        });
    }

    #[test]
    fn first_built_in_default_saved_setting_falls_back_to_canonical_default() {
        with_isolated_settings("first-default-home", |_| {
            let home = crate::test_env::process_home();
            let settings = AppSettings {
                appearance: "dark".into(),
                app_font_size: "medium".into(),
                workspace_path: Some(crate::path_utils::LEGACY_FIRST_DEFAULT_DISPLAY.into()),
                enabled_target_ids: vec![],
                enabled_harness_ids: crate::agent_targets::default_enabled_harness_ids(),
                accent_color: None,
                background_color: None,
                foreground_color: None,
                motion: "full".into(),
                reduce_motion: false,
                landing_view: "start".into(),
                revision: 0,
                target_defaults_version: crate::settings::TARGET_DEFAULTS_VERSION,
                last_seen_version: None,
                base_skill_workspace: None,
                update_check: "ask".into(),
                last_update_check: None,
            };
            let candidate = configured_workspace_path(&settings).expect("candidate");
            assert_eq!(candidate, home.join(".config/riggverk"));
        });
    }

    #[test]
    fn unconfigured_workspace_diagnostics_when_home_unavailable() {
        let settings = AppSettings::default();
        let diag = workspace_diagnostics_for_unconfigured(&settings);

        assert_eq!(diag.error.as_deref(), Some(NO_WORKSPACE_SELECTED));
        assert!(diag.candidate_path.is_empty());
        assert!(!diag.valid);
    }

    #[test]
    fn scrub_stale_workspace_path_clears_invalid_persisted_path() {
        let mut settings = AppSettings {
            appearance: "dark".into(),
            app_font_size: "medium".into(),
            workspace_path: Some(
                std::env::temp_dir()
                    .join("riggverk-scrub-missing")
                    .to_string_lossy()
                    .into_owned(),
            ),
            enabled_target_ids: vec![],
            enabled_harness_ids: crate::agent_targets::default_enabled_harness_ids(),
            accent_color: None,
            background_color: None,
            foreground_color: None,
            motion: "full".into(),
            reduce_motion: false,
            landing_view: "start".into(),
            revision: 0,
            target_defaults_version: crate::settings::TARGET_DEFAULTS_VERSION,
            last_seen_version: None,
            base_skill_workspace: None,
            update_check: "ask".into(),
            last_update_check: None,
        };

        assert!(scrub_stale_workspace_path(&mut settings));
        assert_eq!(settings.workspace_path, None);
    }

    #[test]
    fn scrub_stale_workspace_path_keeps_a_used_folder() {
        let root = setup_used_folder("scrub-valid");
        let path = root.to_string_lossy().into_owned();
        let mut settings = AppSettings {
            appearance: "dark".into(),
            app_font_size: "medium".into(),
            workspace_path: Some(path),
            enabled_target_ids: vec![],
            enabled_harness_ids: crate::agent_targets::default_enabled_harness_ids(),
            accent_color: None,
            background_color: None,
            foreground_color: None,
            motion: "full".into(),
            reduce_motion: false,
            landing_view: "start".into(),
            revision: 0,
            target_defaults_version: crate::settings::TARGET_DEFAULTS_VERSION,
            last_seen_version: None,
            base_skill_workspace: None,
            update_check: "ask".into(),
            last_update_check: None,
        };

        assert!(!scrub_stale_workspace_path(&mut settings));
        assert!(settings.workspace_path.is_some());
        assert!(persisted_workspace_path_is_valid(
            settings.workspace_path.as_ref().expect("path")
        ));
        cleanup(&root);
    }

    #[test]
    fn reset_clears_a_saved_custom_folder_and_leaves_its_records() {
        with_isolated_settings("reset-custom-home", |home| {
            let custom = home.join("my-workspace");
            write_file(&custom, ".riggverk/managed-state.json", "{}");
            let saved = canonical_string(&custom);
            save_workspace_path(&saved);
            assert_eq!(
                configured_workspace_path(&crate::settings::load()),
                Some(PathBuf::from(&saved))
            );

            let reset = reset_active_workspace_path().expect("reset");
            assert_eq!(reset.workspace_path, None);
            assert_eq!(crate::settings::load().workspace_path, None);
            assert_eq!(
                configured_workspace_path(&crate::settings::load()),
                Some(default_installed_workspace_path().expect("default path"))
            );
            assert!(
                custom.join(".riggverk/managed-state.json").is_file(),
                "the old folder and its records are left alone"
            );
        });
    }

    #[test]
    fn reset_without_a_saved_folder_changes_nothing() {
        with_isolated_settings("reset-default-home", |_| {
            let before = crate::settings::load();
            let reset = reset_active_workspace_path().expect("reset");
            assert_eq!(reset.workspace_path, None);
            assert_eq!(reset.revision, before.revision, "nothing was written");
        });
    }

    #[test]
    fn reset_is_refused_while_the_env_override_is_set() {
        with_isolated_settings("reset-env-home", |home| {
            let custom = home.join("my-workspace");
            write_file(&custom, ".riggverk/managed-state.json", "{}");
            let saved = canonical_string(&custom);
            save_workspace_path(&saved);
            unsafe { std::env::set_var("RIGGVERK_WORKSPACE_PATH", "/somewhere/else") };

            let error = reset_active_workspace_path().expect_err("the env override is reported");
            assert!(error.contains("RIGGVERK_WORKSPACE_PATH"), "{error}");
            assert_eq!(
                crate::settings::load().workspace_path.as_deref(),
                Some(saved.as_str()),
                "the saved folder is untouched"
            );
        });
    }
}
