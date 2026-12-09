//! App updates through tauri-plugin-updater, off until the release config turns them on.
//!
//! Updates are on only when `plugins.updater` in tauri.conf.json names a public key and an HTTPS endpoint and
//! binds the signature to the version (`requireSignedVersion`); see docs/RELEASE.md, "Turning on updates". Until
//! then the plugin is not registered, the menu has no "Check for Updates…" item, the UI shows nothing, and these
//! commands make no network request.
//!
//! Everything runs here, never in the webview: the webview gets no updater permission (the plugin's own commands
//! are not in any capability) and the CSP is unchanged. A check keeps the update it found; the install takes the
//! version the user reviewed and installs only that update, so what is installed is what was shown. Nothing is
//! downloaded or installed without the user pressing "Download and restart", and the app never installs an older
//! version (`allowDowngrades` stays off).

use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Progress of a download and install, for the review overlay.
pub const UPDATE_PROGRESS_EVENT: &str = "app-update-progress";
/// Sent by the "Check for Updates…" menu item; the UI runs a check the user asked for.
pub const UPDATE_MENU_EVENT: &str = "app-update-check-requested";

/// How long a check may take before it is given up (offline, a slow network).
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the check or the download may wait for the next bytes (connecting, the response, each read) before it is
/// given up as stalled. It restarts with every read, so a slow download that keeps arriving is never cut off.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
/// A daily check runs when the last successful one is at least this old.
pub const DAILY_INTERVAL_SECS: u64 = 24 * 60 * 60;
/// At most about ten progress events per second; the last chunk and phase changes are always sent.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

pub const MOVE_TO_APPLICATIONS: &str =
    "Move Riggverk to Applications first, then open it from there. It is running from a disk image or a quarantined download, where it cannot be replaced.";
/// The app or its folder is not writable for this user; the app never asks for an administrator password instead.
pub const APP_NOT_WRITABLE: &str =
    "Your account cannot change Riggverk or the folder it is in, so it cannot be replaced there. Ask whoever installed it to install the new version, or move it to a folder you can write to and open it from there.";
/// Another account can write the app's folder: the plugin may rename the app away and the new one in by path, and the
/// name is free in between.
pub const APP_FOLDER_SHARED: &str =
    "Move Riggverk to Applications or to a folder of your own, then open it from there. Other accounts on this Mac can write to the folder it is in, so it cannot be replaced there safely.";
#[cfg(not(target_os = "linux"))]
pub const NOT_INSTALLED: &str = "Updates apply to an installed Riggverk.app only.";
#[cfg(target_os = "linux")]
pub const NOT_INSTALLED: &str = "Updates apply to the Riggverk AppImage only.";
/// The plugin moves the running AppImage into a temporary folder and writes the new one at its path, so the folder
/// must be the user's own: writable by the user and by no one else.
#[cfg(target_os = "linux")]
pub const MOVE_APPIMAGE: &str =
    "Move the Riggverk AppImage to a folder of your own that only you can write to, such as ~/Applications, then open it from there.";
/// A .deb or .rpm install belongs to the package manager; the app never asks for an administrator password.
#[cfg(target_os = "linux")]
pub const PACKAGE_INSTALLED: &str =
    "Riggverk was installed as a .deb or .rpm package. Download the new package from the release page and install it the same way.";
pub const APPLY_RUNNING: &str =
    "Riggverk is applying changes. Wait until they are finished, then download the new version.";
pub const STALE_REVIEW: &str =
    "The version on offer is not the one you reviewed. Check for updates again.";
pub const SIGNATURE_MISMATCH: &str =
    "The download did not match Riggverk's signature. Nothing was changed.";
const CHECK_FAILED: &str =
    "Could not check for a new version. Check your connection and try again.";
const DOWNLOAD_FAILED: &str = "The download failed. Nothing was changed.";

/// Whether the release config turns updates on, read once from the app's config. A config that names a key and an
/// endpoint but weakens the checks (no `requireSignedVersion`, downgrades, a `dangerous*` switch, plain HTTP) is a
/// mistake, and counts as off rather than as a weaker updater.
pub fn configured(config: &tauri::Config) -> bool {
    config_problem(config.plugins.0.get("updater")).is_none()
}

/// Why `plugins.updater` does not turn updates on; `None` when it does. The block is read as the plugin reads it,
/// so an option set under its kebab-case alias (`allow-downgrades`) counts as well.
pub fn config_problem(updater: Option<&Value>) -> Option<&'static str> {
    let Some(updater) = updater else {
        return Some("no plugins.updater");
    };
    let Ok(config) = serde_json::from_value::<tauri_plugin_updater::Config>(updater.clone()) else {
        return Some("plugins.updater is not a valid updater config");
    };
    if config.pubkey.trim().is_empty() {
        return Some("plugins.updater has no pubkey");
    }
    if config.endpoints.is_empty() {
        return Some("plugins.updater has no endpoints");
    }
    if !config.endpoints.iter().all(|url| url.scheme() == "https") {
        return Some("every plugins.updater endpoint must be https");
    }
    if !config.require_signed_version {
        return Some("plugins.updater must set requireSignedVersion to true");
    }
    if config.allow_downgrades {
        return Some("plugins.updater must not allow downgrades");
    }
    if config.dangerous_insecure_transport_protocol
        || config.dangerous_accept_invalid_certs
        || config.dangerous_accept_invalid_hostnames
    {
        return Some("plugins.updater must not turn on a dangerous* option");
    }
    None
}

/// What a check found. `available` keeps what the review overlay shows.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum UpdateCheck {
    /// Updates are off, or an automatic check was not due or not allowed: nothing was requested.
    Skipped,
    UpToDate {
        current_version: String,
    },
    Available {
        version: String,
        current_version: String,
        /// Release notes as Markdown source; unsigned, so the review renders them without raw HTML.
        notes: Option<String>,
        /// RFC 3339 publication date, when the manifest has one.
        date: Option<String>,
        /// The app bundle the update replaces, `~/...` when under the home folder.
        app_path: Option<String>,
        /// Why this copy cannot be replaced (run from a disk image, translocated, in a folder the user cannot write
        /// or, for the AppImage, one others can write); the review says so.
        blocked: Option<String>,
    },
}

/// What the UI needs before any check: whether to show anything at all.
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct AppUpdateInfo {
    pub configured: bool,
    pub current_version: String,
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePhase {
    Download,
    Install,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct UpdateProgress {
    pub phase: UpdatePhase,
    pub downloaded: u64,
    pub total: Option<u64>,
}

/// The update the last check found, kept for the install of exactly that version.
#[derive(Default)]
pub struct UpdateState {
    pending: Mutex<Option<Update>>,
    installing: Mutex<bool>,
}

/// Registers the plugin and the state when updates are on; a build without the config gets neither.
pub fn plugin<R: Runtime>() -> tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config> {
    tauri_plugin_updater::Builder::new().build()
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Whether an automatic check is allowed and due: the user chose "daily" and the last successful check is at
/// least a day old (or in the future, after a clock change).
pub fn automatic_check_due(update_check: &str, last_update_check: Option<u64>, now: u64) -> bool {
    update_check == "daily"
        && last_update_check.is_none_or(|last| last > now || now - last >= DAILY_INTERVAL_SECS)
}

/// The `.app` bundle that holds `exe` (`…/Riggverk.app/Contents/MacOS/riggverk`), if it is one.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|path| path.extension().is_some_and(|ext| ext == "app"))
        .map(Path::to_path_buf)
}

/// Why the app at `bundle` cannot be replaced in place: App Translocation (a quarantined download opened where it
/// lies runs from a randomized read-only mount), a read-only volume (the disk image itself), or a bundle or folder
/// this user cannot write. The plugin would install into the last one with administrator rights, which the app never
/// asks for. Last, a folder another account can write ([`others_can_change_folder`]): where the volume has no atomic
/// swap, the plugin renames the app away and the new one in by path, and someone else could take the name in between.
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub fn install_blocker(bundle: &Path) -> Option<&'static str> {
    let translocated = bundle
        .components()
        .any(|part| matches!(part, Component::Normal(name) if name == "AppTranslocation"));
    if translocated || read_only_volume(bundle) {
        return Some(MOVE_TO_APPLICATIONS);
    }
    let folder = bundle.parent().unwrap_or(Path::new("/"));
    if !writable(bundle) || !writable(folder) {
        return Some(APP_NOT_WRITABLE);
    }
    if shared_folder(folder) {
        return Some(APP_FOLDER_SHARED);
    }
    None
}

/// Whether an account other than the user (`euid`), root or an administrator can create or replace entries in a
/// folder with this owner, group and mode: it belongs to another account, everyone can write it, or a group can
/// that is neither root's, the administrators' (`admin_gid`) nor the user's private group. The sticky bit changes
/// nothing here: it protects an existing entry, not a name that is free for a moment. Mode bits only; ACLs are not
/// read.
#[cfg(unix)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn others_can_change_folder(
    dir: crate::path_safety::DirOwnership,
    euid: u32,
    admin_gid: Option<u32>,
    private_group: bool,
) -> bool {
    let trusted_group = dir.gid == 0 || Some(dir.gid) == admin_gid || private_group;
    (dir.uid != 0 && dir.uid != euid)
        || dir.mode & 0o002 != 0
        || (dir.mode & 0o020 != 0 && !trusted_group)
}

/// Whether `folder` is one another account can write ([`others_can_change_folder`]); a folder that cannot be read
/// counts as one.
#[cfg(unix)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn shared_folder(folder: &Path) -> bool {
    use crate::path_safety::{trusted_admin_gid, user_private_gid, DirOwnership};
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(folder) else {
        return true;
    };
    let ownership = DirOwnership {
        uid: meta.uid(),
        gid: meta.gid(),
        mode: meta.mode(),
    };
    others_can_change_folder(
        ownership,
        crate::skill_sources::effective_uid(),
        trusted_admin_gid(),
        Some(ownership.gid) == user_private_gid(),
    )
}

#[cfg(not(unix))]
fn shared_folder(_folder: &Path) -> bool {
    false
}

/// Whether this user can write `path` (`access(W_OK)`, which also reads ACLs and read-only mounts).
#[cfg(unix)]
fn writable(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    // SAFETY: `c_path` is a valid NUL-terminated string.
    unsafe { libc::access(c_path.as_ptr(), libc::W_OK) == 0 }
}

#[cfg(not(unix))]
fn writable(_path: &Path) -> bool {
    true
}

/// Whether `folder` is this user's own: the user can write it, it belongs to the user, and no one else can write
/// it, the user's private group aside (the rule the data folder follows, [`crate::path_safety::own_folder_rule`]).
#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn own_folder(folder: &Path) -> bool {
    use crate::path_safety::{own_folder_rule, user_private_gid, DirOwnership};
    use std::os::unix::fs::MetadataExt;
    let Ok(meta) = std::fs::metadata(folder) else {
        return false;
    };
    let ownership = DirOwnership {
        uid: meta.uid(),
        gid: meta.gid(),
        mode: meta.mode(),
    };
    let private_group = Some(ownership.gid) == user_private_gid();
    meta.is_dir()
        && writable(folder)
        && own_folder_rule(
            ownership,
            crate::skill_sources::effective_uid(),
            private_group,
        )
        .is_ok()
}

#[cfg(unix)]
fn read_only_volume(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut stat = std::mem::MaybeUninit::<libc::statvfs>::uninit();
    // SAFETY: `c_path` is a valid NUL-terminated string and `stat` is a writable statvfs the call fills in.
    let result = unsafe { libc::statvfs(c_path.as_ptr(), stat.as_mut_ptr()) };
    if result != 0 {
        return false;
    }
    // SAFETY: statvfs returned 0, so it initialized `stat`.
    let stat = unsafe { stat.assume_init() };
    stat.f_flag & libc::ST_RDONLY != 0
}

#[cfg(not(unix))]
fn read_only_volume(_path: &Path) -> bool {
    false
}

/// Why the AppImage at `appimage` cannot be replaced in place: its folder is not this user's own ([`own_folder`]).
/// The plugin moves the running AppImage away and writes the new one at the same path, so the folder must be one
/// this user can write (not a system folder or a read-only mount) and no other user can (not `/tmp` or another
/// shared folder, where someone else could take the name in between).
#[cfg(target_os = "linux")]
pub fn appimage_blocker(appimage: &Path) -> Option<&'static str> {
    let folder = appimage.parent().unwrap_or(Path::new("/"));
    (!own_folder(folder)).then_some(MOVE_APPIMAGE)
}

/// Where this app runs from and whether it can be replaced there: `Err` when it is not an installed bundle.
#[cfg(not(target_os = "linux"))]
fn current_bundle() -> Result<(PathBuf, Option<&'static str>), &'static str> {
    let exe = std::env::current_exe().map_err(|_| NOT_INSTALLED)?;
    let bundle = bundle_of(&exe).ok_or(NOT_INSTALLED)?;
    let blocker = install_blocker(&bundle);
    Ok((bundle, blocker))
}

/// Where this app runs from and whether it can be replaced there. Only the AppImage updates itself (the plugin
/// replaces the file `$APPIMAGE` names); a .deb or .rpm install is left to the package manager, and a build that is
/// no bundle (`cargo run`, `tauri dev`) is not installed.
#[cfg(target_os = "linux")]
fn current_bundle() -> Result<(PathBuf, Option<&'static str>), &'static str> {
    use tauri::utils::{config::BundleType, platform::bundle_type};
    match bundle_type() {
        Some(BundleType::AppImage) => {
            let appimage = std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .ok_or(NOT_INSTALLED)?;
            let blocker = appimage_blocker(&appimage);
            Ok((appimage, blocker))
        }
        Some(BundleType::Deb | BundleType::Rpm) => Err(PACKAGE_INSTALLED),
        _ => Err(NOT_INSTALLED),
    }
}

/// What the user must do when the plugin finds the app cannot be replaced where it is.
#[cfg(not(target_os = "linux"))]
fn cannot_replace() -> &'static str {
    MOVE_TO_APPLICATIONS
}

#[cfg(target_os = "linux")]
fn cannot_replace() -> &'static str {
    MOVE_APPIMAGE
}

fn shown_path(path: &Path) -> String {
    let home = crate::platform_paths::PlatformEnv::from_process_env().home;
    match home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok())
    {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// An updater error as the user reads it. The plugin's messages are technical; a signature problem is named.
fn user_error(error: &tauri_plugin_updater::Error, fallback: &str) -> String {
    use tauri_plugin_updater::Error;
    match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::MissingSignedVersion
        | Error::SignedVersionMismatch { .. } => SIGNATURE_MISMATCH.to_string(),
        Error::TempDirNotOnSameMountPoint => cannot_replace().to_string(),
        _ => fallback.to_string(),
    }
}

#[tauri::command]
pub fn get_app_update_info<R: Runtime>(app: AppHandle<R>) -> AppUpdateInfo {
    AppUpdateInfo {
        configured: configured(app.config()),
        current_version: app.package_info().version.to_string(),
    }
}

/// Looks for a new version. `automatic` is the daily check at startup: it runs only when the saved settings say
/// "daily" and a day has passed, and is skipped (no request) otherwise. A manual check (the menu item, the
/// Settings button) always asks.
#[tauri::command]
pub async fn check_app_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, UpdateState>,
    automatic: bool,
) -> Result<UpdateCheck, String> {
    if !configured(app.config()) {
        return Ok(UpdateCheck::Skipped);
    }
    if automatic {
        let settings = crate::settings::load();
        if !automatic_check_due(
            &settings.update_check,
            settings.last_update_check,
            now_secs(),
        ) {
            return Ok(UpdateCheck::Skipped);
        }
    }
    // The update keeps this client setup for its download, but not the check's total timeout.
    // `https_only` also covers redirects and the manifest's download URL, which the plugin only
    // warns about.
    let updater = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        .configure_client(|client| client.read_timeout(STALL_TIMEOUT).https_only(true))
        .build()
        .map_err(|error| user_error(&error, CHECK_FAILED))?;
    let found = updater
        .check()
        .await
        .map_err(|error| user_error(&error, CHECK_FAILED))?;
    let current_version = app.package_info().version.to_string();
    let Some(update) = found else {
        *state.pending.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return Ok(UpdateCheck::UpToDate { current_version });
    };
    let (app_path, blocked) = match current_bundle() {
        Ok((bundle, blocker)) => (Some(shown_path(&bundle)), blocker.map(str::to_string)),
        Err(reason) => (None, Some(reason.to_string())),
    };
    let found = UpdateCheck::Available {
        version: update.version.clone(),
        current_version,
        notes: update.body.clone(),
        date: update
            .raw_json
            .get("pub_date")
            .and_then(Value::as_str)
            .map(str::to_string),
        app_path,
        blocked,
    };
    *state.pending.lock().unwrap_or_else(|e| e.into_inner()) = Some(update);
    Ok(found)
}

/// Clears the flag that keeps a second install out, whatever way the install ends.
struct Installing<'a>(&'a Mutex<bool>);

impl Drop for Installing<'_> {
    fn drop(&mut self) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = false;
    }
}

/// Downloads the update the last check found, if it is `version` (the one the user reviewed), verifies its
/// signature, replaces the app bundle and restarts. Refused while an apply runs; nothing is changed on any error.
#[tauri::command]
pub async fn install_app_update<R: Runtime>(
    app: AppHandle<R>,
    state: State<'_, UpdateState>,
    version: String,
) -> Result<(), String> {
    if !configured(app.config()) {
        return Err("Updates are not turned on in this build.".to_string());
    }
    if let (_, Some(blocker)) = current_bundle()? {
        return Err(blocker.to_string());
    }
    let update = state
        .pending
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .filter(|update| update.version == version)
        .ok_or(STALE_REVIEW)?;
    {
        let mut installing = state.installing.lock().unwrap_or_else(|e| e.into_inner());
        if *installing {
            return Err("The new version is already being installed.".to_string());
        }
        *installing = true;
    }
    let _installing = Installing(&state.installing);
    // Fail before the download when an apply runs; the install below takes the lock for real.
    drop(crate::mutation_lock::try_acquire(APPLY_RUNNING)?);

    let mut downloaded = 0u64;
    let mut last_emit: Option<Instant> = None;
    let emitter = app.clone();
    let bytes = update
        .download(
            |chunk, total| {
                downloaded += chunk as u64;
                let finished = total.is_some_and(|total| downloaded >= total);
                if finished || last_emit.is_none_or(|at| at.elapsed() >= PROGRESS_INTERVAL) {
                    last_emit = Some(Instant::now());
                    let _ = emitter.emit(
                        UPDATE_PROGRESS_EVENT,
                        UpdateProgress {
                            phase: UpdatePhase::Download,
                            downloaded,
                            total,
                        },
                    );
                }
            },
            || {},
        )
        .await
        .map_err(|error| user_error(&error, DOWNLOAD_FAILED))?;
    let _ = app.emit(
        UPDATE_PROGRESS_EVENT,
        UpdateProgress {
            phase: UpdatePhase::Install,
            downloaded,
            total: Some(downloaded),
        },
    );
    // No apply may start while the bundle is swapped, and none may be running.
    let mutation = crate::mutation_lock::try_acquire(APPLY_RUNNING)?;
    update.install(&bytes).map_err(|error| {
        user_error(
            &error,
            "The new version could not be installed. Nothing was changed.",
        )
    })?;
    // The restart is only requested here; keep the lock until the process exits, so no apply starts and is cut off.
    std::mem::forget(mutation);
    app.request_restart();
    Ok(())
}

/// Lets the "Check for Updates…" menu item reach the UI.
pub fn request_check_from_menu<R: Runtime>(app: &AppHandle<R>) {
    if let Some(window) = app.get_webview_window(crate::window_placement::MAIN_WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
    let _ = app.emit(UPDATE_MENU_EVENT, ());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn on() -> Value {
        json!({
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6IHRlc3Q=",
            "endpoints": ["https://github.com/hugrverk/riggverk/releases/latest/download/latest.json"],
            "requireSignedVersion": true
        })
    }

    #[test]
    fn updates_are_off_without_a_complete_and_strict_config() {
        assert_eq!(config_problem(None), Some("no plugins.updater"));
        assert_eq!(config_problem(Some(&on())), None);
        let with = |key: &str, value: Value| {
            let mut config = on();
            config[key] = value;
            config_problem(Some(&config))
        };
        assert!(with("pubkey", json!("  ")).is_some());
        assert!(with("endpoints", json!([])).is_some());
        assert!(with("endpoints", json!(["http://example.invalid/latest.json"])).is_some());
        assert!(with("requireSignedVersion", json!(false)).is_some());
        assert!(with("allowDowngrades", json!(true)).is_some());
        assert!(with("dangerousAcceptInvalidCerts", json!(true)).is_some());
        assert!(with("allow-downgrades", json!(true)).is_some());
        assert!(with("dangerous-accept-invalid-certs", json!(true)).is_some());
        let mut unbound = on();
        unbound
            .as_object_mut()
            .expect("object")
            .remove("requireSignedVersion");
        assert!(config_problem(Some(&unbound)).is_some());
    }

    #[test]
    fn the_shipped_config_keeps_updates_off_or_strict() {
        let conf: Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).expect("valid JSON");
        let updater = conf.pointer("/plugins/updater");
        if let Some(updater) = updater {
            assert_eq!(
                config_problem(Some(updater)),
                None,
                "a plugins.updater block must turn updates on fully"
            );
        }
        // The webview never gets the plugin's commands.
        let capability = include_str!("../capabilities/default.json");
        assert!(!capability.contains("updater"));
    }

    #[test]
    fn only_a_daily_choice_with_a_day_passed_checks_on_its_own() {
        let now = 10 * DAILY_INTERVAL_SECS;
        assert!(automatic_check_due("daily", None, now));
        assert!(automatic_check_due(
            "daily",
            Some(now - DAILY_INTERVAL_SECS),
            now
        ));
        assert!(!automatic_check_due("daily", Some(now - 60), now));
        assert!(
            automatic_check_due("daily", Some(now + 3600), now),
            "a clock set back does not stop checks"
        );
        for choice in ["ask", "manual", ""] {
            assert!(!automatic_check_due(choice, None, now), "{choice}");
        }
    }

    #[test]
    fn the_bundle_is_found_above_the_executable() {
        let exe = Path::new("/Applications/Riggverk.app/Contents/MacOS/riggverk");
        assert_eq!(
            bundle_of(exe),
            Some(PathBuf::from("/Applications/Riggverk.app"))
        );
        assert_eq!(
            bundle_of(Path::new("/repo/src-tauri/target/debug/riggverk")),
            None
        );
    }

    #[test]
    fn a_translocated_or_read_only_app_must_be_moved_first() {
        let translocated = Path::new(
            "/private/var/folders/xy/T/AppTranslocation/0A1B2C3D-0000-0000-0000-000000000000/d/Riggverk.app",
        );
        assert_eq!(install_blocker(translocated), Some(MOVE_TO_APPLICATIONS));
        // The bundle and its folder must be writable, so not the temp dir itself (its parent is `/` on Linux).
        let folder = scratch_folder("writable-app", 0o700);
        let bundle = folder.join("Riggverk.app");
        std::fs::create_dir_all(&bundle).expect("dummy bundle");
        let blocker = install_blocker(&bundle);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(blocker, None);
    }

    /// A folder of this test's own under the temp dir, set to `mode` on Unix.
    fn scratch_folder(label: &str, mode: u32) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("riggverk-{label}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("scratch folder");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode))
                .expect("scratch folder mode");
        }
        #[cfg(not(unix))]
        let _ = mode;
        folder
    }

    #[cfg(unix)]
    #[test]
    fn only_a_folder_this_user_owns_and_alone_can_write_is_its_own() {
        use std::os::unix::fs::PermissionsExt;
        let folder = scratch_folder("own-folder", 0o700);
        let own = own_folder(&folder);
        let mut shared = Vec::new();
        for mode in [0o1777, 0o777, 0o757] {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode))
                .expect("shared mode");
            shared.push((mode, own_folder(&folder)));
        }
        let missing = own_folder(&folder.join("missing"));
        let _ = std::fs::remove_dir_all(&folder);
        assert!(own, "a 0700 folder of this user's own");
        for (mode, own) in shared {
            assert!(
                !own,
                "a folder others can write ({mode:o}) is not the user's own"
            );
        }
        assert!(!missing);
        if unsafe { libc::geteuid() } != 0 {
            assert!(!own_folder(Path::new("/usr/bin")), "a system folder");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn an_appimage_in_a_folder_it_cannot_write_must_be_moved_first() {
        // Not the temp dir itself: /tmp is a sticky folder everyone can write (1777).
        let folder = scratch_folder("own-appimage", 0o700);
        let writable = folder.join("Riggverk.AppImage");
        let blocker = appimage_blocker(&writable);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(blocker, None);
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(
                appimage_blocker(Path::new("/usr/bin/Riggverk.AppImage")),
                Some(MOVE_APPIMAGE)
            );
        }
    }

    /// The plugin renames the running AppImage away and writes the new one at the vacated name by path, so in a
    /// sticky folder other users can write (such as /tmp) another user can take the name in between.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_appimage_in_a_folder_other_users_can_write_must_be_moved_first() {
        use std::os::unix::fs::PermissionsExt;
        let folder =
            std::env::temp_dir().join(format!("riggverk-shared-appimage-{}", std::process::id()));
        std::fs::create_dir_all(&folder).expect("scratch folder");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o1777))
            .expect("sticky world-writable folder");
        let appimage = folder.join("Riggverk.AppImage");
        std::fs::write(&appimage, b"\x7fELF dummy").expect("dummy AppImage");
        let blocker = appimage_blocker(&appimage);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(
            blocker,
            Some(MOVE_APPIMAGE),
            "an AppImage in a sticky world-writable folder must not be replaced in place"
        );
    }

    /// On PermissionDenied the plugin moves the user-owned staged bundle into place with administrator rights, so
    /// a bundle whose folder this user cannot write must be refused before any download.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_app_in_a_folder_it_cannot_write_must_not_be_installed() {
        use std::os::unix::fs::PermissionsExt;
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        let folder =
            std::env::temp_dir().join(format!("riggverk-locked-app-{}", std::process::id()));
        let bundle = folder.join("Riggverk.app");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).expect("dummy bundle");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o555))
            .expect("read-only folder");
        let blocker = install_blocker(&bundle);
        let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o755));
        let _ = std::fs::remove_dir_all(&folder);
        assert!(
            blocker.is_some(),
            "an app in a folder this user cannot write must not reach the administrator-privileged install"
        );
    }

    /// When the atomic swap is not available the plugin renames the app away and the new one in by path, so in a
    /// folder other accounts can write (sticky or not) someone else could take the name in between.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_app_in_a_folder_other_accounts_can_write_must_be_moved_first() {
        use std::os::unix::fs::PermissionsExt;
        let folder =
            std::env::temp_dir().join(format!("riggverk-shared-app-{}", std::process::id()));
        let bundle = folder.join("Riggverk.app");
        std::fs::create_dir_all(bundle.join("Contents/MacOS")).expect("dummy bundle");
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o1777))
            .expect("sticky world-writable folder");
        let shared = install_blocker(&bundle);
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o700))
            .expect("private folder");
        let private = install_blocker(&bundle);
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(shared, Some(APP_FOLDER_SHARED));
        assert_eq!(private, None);
        // The usual place: root's, writable by the administrators.
        assert!(!shared_folder(Path::new("/Applications")));
    }

    #[cfg(unix)]
    #[test]
    fn the_app_folder_rule_accepts_applications_and_refuses_shared_folders() {
        use crate::path_safety::DirOwnership;
        let (user, other, admin) = (501, 502, Some(80));
        let dir = |uid, gid, mode| DirOwnership { uid, gid, mode };
        // /Applications: root, group admin, 0775.
        assert!(!others_can_change_folder(
            dir(0, 80, 0o40775),
            user,
            admin,
            false
        ));
        // A folder of the user's own, with and without its private group writing.
        assert!(!others_can_change_folder(
            dir(user, 20, 0o40755),
            user,
            admin,
            false
        ));
        assert!(!others_can_change_folder(
            dir(user, 700, 0o40775),
            user,
            admin,
            true
        ));
        // The Shared folder (root, 1777): the sticky bit does not help, the name is free between the two renames.
        assert!(others_can_change_folder(
            dir(0, 0, 0o41777),
            user,
            admin,
            false
        ));
        assert!(others_can_change_folder(
            dir(user, 20, 0o40777),
            user,
            admin,
            false
        ));
        // A group that is neither root's, the administrators' nor the user's private one.
        assert!(others_can_change_folder(
            dir(user, 20, 0o40775),
            user,
            admin,
            false
        ));
        // Another account's folder, even one only that account can write.
        assert!(others_can_change_folder(
            dir(other, 20, 0o40755),
            user,
            admin,
            false
        ));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_read_only_volume_is_detected() {
        // The system volume is mounted read-only on every supported macOS.
        assert!(read_only_volume(Path::new("/System/Library")));
        assert!(!read_only_volume(&std::env::temp_dir()));
    }
}
