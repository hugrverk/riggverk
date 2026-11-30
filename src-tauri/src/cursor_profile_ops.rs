use std::fs;
use std::path::{Path, PathBuf};

#[cfg(test)]
use crate::commands::backups::backup_root;
#[cfg(test)]
use crate::commands::cursor_profile::manifest_recommended_skills;
use crate::commands::cursor_profile::{
    cursor_root, default_playwright_mcp_config_path, json_has_unsafe_literals, npx_prefix_path,
    playwright_output_path, resolve_playwright_browsers_path, transform_playwright_template_value,
};

pub(crate) const LEGACY_MCP_ALLOWLIST_ENTRY: &str = "playwright:*";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LegacyPermissionCleanupStatus {
    NotNeeded,
    Clean,
    Planned,
    BlockedInvalidJson,
    BlockedInvalidAllowlist,
}

impl LegacyPermissionCleanupStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotNeeded => "not-needed",
            Self::Clean => "clean",
            Self::Planned => "planned",
            Self::BlockedInvalidJson => "blocked-invalid-json",
            Self::BlockedInvalidAllowlist => "blocked-invalid-allowlist",
        }
    }
}

pub(crate) fn legacy_permission_cleanup_status(path: &Path) -> LegacyPermissionCleanupStatus {
    if !path.is_file() {
        return LegacyPermissionCleanupStatus::NotNeeded;
    }
    let content = match fs::read_to_string(path) {
        Ok(content) => content,
        Err(_) => return LegacyPermissionCleanupStatus::BlockedInvalidJson,
    };
    let data: serde_json::Value = match serde_json::from_str(&content) {
        Ok(data) => data,
        Err(_) => return LegacyPermissionCleanupStatus::BlockedInvalidJson,
    };
    let Some(object) = data.as_object() else {
        return LegacyPermissionCleanupStatus::BlockedInvalidJson;
    };
    let Some(mcp) = object.get("mcpAllowlist") else {
        return LegacyPermissionCleanupStatus::Clean;
    };
    let Some(existing) = mcp.as_array() else {
        return LegacyPermissionCleanupStatus::BlockedInvalidAllowlist;
    };
    if existing
        .iter()
        .any(|item| item.as_str() == Some(LEGACY_MCP_ALLOWLIST_ENTRY))
    {
        LegacyPermissionCleanupStatus::Planned
    } else {
        LegacyPermissionCleanupStatus::Clean
    }
}
use crate::cursor_profile_paths::{normalized_path_key, CursorProfilePaths};
#[cfg(test)]
use crate::skills_install::discover_workspace_skills;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileRunOutput {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
    pub exit_code: i32,
}

/// `YYYYMMDD-HHMMSS` in UTC, the directory name format the Backups view recognizes.
#[cfg(test)]
fn utc_backup_timestamp(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let secs_of_day = unix_secs % 86_400;
    // Days since 1970-01-01 to a proleptic Gregorian date (Hinnant's civil_from_days).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}{month:02}{day:02}-{:02}{:02}{:02}",
        secs_of_day / 3_600,
        secs_of_day % 3_600 / 60,
        secs_of_day % 60
    )
}

/// First backup destination at or after `now_secs` that does not exist yet, so a second
/// backup of the same file within one second never overwrites the first.
#[cfg(test)]
fn unique_backup_dest(
    root: &Path,
    label: &str,
    file_name: &std::ffi::OsStr,
    now_secs: u64,
) -> Result<PathBuf, String> {
    for offset in 0..10_000u64 {
        let dest = root
            .join(utc_backup_timestamp(now_secs + offset))
            .join(label)
            .join(file_name);
        if fs::symlink_metadata(&dest).is_err() {
            return Ok(dest);
        }
    }
    Err(format!(
        "no free backup slot for {}",
        file_name.to_string_lossy()
    ))
}

#[cfg(test)]
fn backup_file_before_write(path: &Path, label: &str) -> Result<(), String> {
    if !path.is_file() {
        return Ok(());
    }
    let root = backup_root()?;
    let file_name = path
        .file_name()
        .ok_or_else(|| format!("backup path has no filename: {}", path.display()))?;
    let now_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .map_err(|e| format!("system clock before unix epoch: {e}"))?;
    let dest = unique_backup_dest(&root, label, file_name, now_secs)?;
    let backup_dir = dest
        .parent()
        .ok_or_else(|| format!("backup destination has no parent: {}", dest.display()))?;
    crate::safe_filesystem::create_private_directory_all_no_symlinks(&root, &root)?;
    crate::safe_filesystem::create_private_directory_all_no_symlinks(backup_dir, &root)?;
    crate::safe_filesystem::copy_private_regular_file_no_symlinks(path, &dest, &root)
        .map_err(|e| format!("backup {}: {e}", path.display()))?;
    Ok(())
}

fn ensure_global_write_target(
    paths: &CursorProfilePaths,
    path: &Path,
    label: &str,
) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err(format!("empty {label} path"));
    }

    let norm_path = normalized_path_key(path);
    let norm_root = normalized_path_key(&paths.profile_root);
    let norm_home = normalized_path_key(&paths.user_home);

    if norm_path == "/"
        || norm_path == "/users"
        || norm_path == norm_root
        || norm_path == format!("{norm_root}/")
        || norm_path == norm_home
        || norm_path == format!("{norm_home}/")
    {
        return Err(format!("refusing broad {label} path: {}", path.display()));
    }

    let expected = match label {
        "mcp" => normalized_path_key(&paths.mcp_config),
        "permissions" => normalized_path_key(&paths.permissions),
        "agents" => normalized_path_key(&paths.agents),
        "skills" => normalized_path_key(&paths.skills),
        _ => return Err(format!("unknown global write label: {label}")),
    };

    if norm_path != expected {
        return Err(format!(
            "refusing non-allowlisted {label} path: {} (expected under {})",
            path.display(),
            paths.profile_root.display()
        ));
    }
    crate::path_safety::reject_symlink_parent_chain(path, &paths.profile_root, label)?;
    Ok(())
}

fn mcp_template_path(workspace_root: &Path) -> PathBuf {
    cursor_root(workspace_root).join("mcp/playwright.mcp.json")
}

#[cfg(test)]
fn read_permissions_target(target_path: &Path) -> Result<serde_json::Value, String> {
    if !target_path.is_file() {
        return Ok(serde_json::Value::Object(serde_json::Map::new()));
    }
    let content =
        fs::read_to_string(target_path).map_err(|e| format!("read permissions target: {e}"))?;
    serde_json::from_str(&content).map_err(|_| "permissions target invalid JSON".to_string())
}

#[cfg(test)]
fn prepare_legacy_permission_cleanup(target_path: &Path) -> Result<Option<String>, String> {
    if !target_path.is_file() {
        return Ok(None);
    }
    let mut data = read_permissions_target(target_path)?;
    let object = data
        .as_object_mut()
        .ok_or_else(|| "permissions data must be an object".to_string())?;
    let Some(mcp) = object.get("mcpAllowlist") else {
        return Ok(None);
    };
    let Some(existing) = mcp.as_array() else {
        return Err("existing permissions mcpAllowlist must be an array".into());
    };
    let has_legacy = existing
        .iter()
        .any(|item| item.as_str() == Some(LEGACY_MCP_ALLOWLIST_ENTRY));
    if !has_legacy {
        return Ok(None);
    }
    let cleaned: Vec<serde_json::Value> = existing
        .iter()
        .filter(|item| item.as_str() != Some(LEGACY_MCP_ALLOWLIST_ENTRY))
        .cloned()
        .collect();
    if cleaned.is_empty() {
        object.shift_remove("mcpAllowlist");
    } else {
        object.insert("mcpAllowlist".into(), serde_json::Value::Array(cleaned));
    }
    serde_json::to_string_pretty(&data)
        .map(|serialized| Some(serialized + "\n"))
        .map_err(|e| format!("serialize permissions: {e}"))
}

/// The sidecar config, the browser cache, the npx prefix folder and the output folder of the
/// Playwright entry.
fn resolve_playwright_paths(home: &Path) -> Option<(PathBuf, PathBuf, PathBuf, PathBuf)> {
    let browsers = resolve_playwright_browsers_path(home)?;
    let config = default_playwright_mcp_config_path(home);
    let npx_prefix = npx_prefix_path(home)?;
    let output = playwright_output_path(home)?;
    Some((config, browsers, npx_prefix, output))
}

pub(crate) fn mcp_diff_status(workspace_root: &Path, paths: &CursorProfilePaths) -> String {
    let template_path = mcp_template_path(workspace_root);
    if !template_path.is_file() {
        return "template-missing".into();
    }
    let Ok(template_content) = fs::read_to_string(&template_path) else {
        return "template-unreadable".into();
    };
    let Ok(template_parsed) = serde_json::from_str::<serde_json::Value>(&template_content) else {
        return "template-invalid".into();
    };
    let Some((config_path, browsers_path, npx_prefix, output_dir)) =
        resolve_playwright_paths(&paths.user_home)
    else {
        return "unsupported".into();
    };
    let expected = template_parsed
        .get("mcpServers")
        .and_then(|v| v.get("playwright"))
        .cloned()
        .map(|value| {
            transform_playwright_template_value(
                &value,
                &config_path.to_string_lossy(),
                &browsers_path.to_string_lossy(),
                &npx_prefix.to_string_lossy(),
                &output_dir.to_string_lossy(),
            )
        });
    let Some(expected) = expected else {
        return "template-invalid".into();
    };
    if !paths.mcp_config.is_file() {
        return "missing".into();
    }
    let Ok(content) = fs::read_to_string(&paths.mcp_config) else {
        return "unreadable".into();
    };
    let Ok(parsed) = serde_json::from_str::<serde_json::Value>(&content) else {
        return "invalid".into();
    };
    // The merge needs an object, and an object or nothing under `mcpServers`.
    let Some(root) = parsed.as_object() else {
        return "invalid".into();
    };
    let servers = root.get("mcpServers");
    if servers.is_some_and(|value| !value.is_object()) {
        return "invalid".into();
    }
    let actual = servers.and_then(|value| value.get("playwright")).cloned();
    if actual == Some(expected) {
        "synced".into()
    } else if actual.is_some() {
        "diverged".into()
    } else {
        "partial".into()
    }
}

fn read_mcp_target(target_path: &Path) -> Result<serde_json::Value, String> {
    if !target_path.is_file() {
        return Ok(serde_json::json!({}));
    }
    let content = fs::read_to_string(target_path).map_err(|e| format!("read MCP target: {e}"))?;
    serde_json::from_str(&content).map_err(|_| "MCP target invalid JSON".to_string())
}

/// Whether `~/.cursor/mcp.json` has `mcpServers` and whether that holds a `playwright` entry, read
/// as the merge reads the file; `Ok(None)` when there is no file. A file the merge would refuse is
/// an error, without its text.
pub(crate) fn read_playwright_presence(target_path: &Path) -> Result<Option<(bool, bool)>, String> {
    if !target_path.is_file() {
        return Ok(None);
    }
    let data = read_mcp_target(target_path)?;
    let object = data
        .as_object()
        .ok_or_else(|| "MCP data must be an object".to_string())?;
    match object.get("mcpServers") {
        None => Ok(Some((false, false))),
        Some(serde_json::Value::Object(servers)) => {
            Ok(Some((true, servers.contains_key("playwright"))))
        }
        Some(_) => Err("mcpServers must be an object".into()),
    }
}

/// `~/.cursor/mcp.json` without the `playwright` entry, written as the merge writes it, and whether
/// `mcpServers` went with it: only with `drop_servers` (the app created it) and nothing left in it.
/// Every other key keeps its value and its place.
pub(crate) fn render_without_playwright(
    target_path: &Path,
    drop_servers: bool,
) -> Result<(String, bool), String> {
    let mut data = read_mcp_target(target_path)?;
    let object = data
        .as_object_mut()
        .ok_or_else(|| "MCP data must be an object".to_string())?;
    let mut dropped = false;
    match object.get_mut("mcpServers") {
        None => {}
        Some(serde_json::Value::Object(servers)) => {
            servers.shift_remove("playwright");
            if drop_servers && servers.is_empty() {
                object.shift_remove("mcpServers");
                dropped = true;
            }
        }
        Some(_) => return Err("mcpServers must be an object".into()),
    }
    serde_json::to_string_pretty(&data)
        .map(|s| (s + "\n", dropped))
        .map_err(|e| format!("serialize MCP: {e}"))
}

fn prepare_mcp_merge(
    template_path: &Path,
    target_path: &Path,
    config_path: &Path,
    browsers_path: &Path,
    npx_prefix: &Path,
    output_dir: &Path,
) -> Result<String, String> {
    let template_content =
        fs::read_to_string(template_path).map_err(|e| format!("read MCP template: {e}"))?;
    let template: serde_json::Value = serde_json::from_str(&template_content)
        .map_err(|e| format!("MCP template invalid JSON: {e}"))?;
    let playwright_entry = template
        .get("mcpServers")
        .and_then(|v| v.get("playwright"))
        .cloned()
        .ok_or_else(|| "MCP template missing playwright server".to_string())?;
    // Only the template entry the app inserts is scanned (before the local paths are filled in,
    // as for the light harnesses): the user's other servers are theirs, and a token in their
    // `env` is no reason to refuse the merge.
    if json_has_unsafe_literals(&serde_json::to_string(&playwright_entry).unwrap_or_default()) {
        return Err("Playwright MCP template entry contains unsafe literals".into());
    }
    let transformed = transform_playwright_template_value(
        &playwright_entry,
        &config_path.to_string_lossy(),
        &browsers_path.to_string_lossy(),
        &npx_prefix.to_string_lossy(),
        &output_dir.to_string_lossy(),
    );

    let mut data = read_mcp_target(target_path)?;
    let object = data
        .as_object_mut()
        .ok_or_else(|| "MCP data must be an object".to_string())?;
    let servers = object
        .entry("mcpServers")
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    if let Some(server_map) = servers.as_object_mut() {
        server_map.insert("playwright".into(), transformed);
    } else {
        return Err("mcpServers must be an object".into());
    }

    serde_json::to_string_pretty(&data)
        .map(|s| s + "\n")
        .map_err(|e| format!("serialize MCP: {e}"))
}

#[cfg(test)]
#[derive(Debug, Clone)]
struct GlobalProfilePlan {
    mcp_serialized: String,
    permissions_cleanup: Option<String>,
}

#[cfg(test)]
fn install_agents(
    workspace_root: &Path,
    paths: &CursorProfilePaths,
    apply: bool,
    label: &str,
    stdout: &mut String,
) -> Result<(), String> {
    ensure_global_write_target(paths, &paths.agents, "agents")?;
    let source_dir = cursor_root(workspace_root).join("agents");
    if !source_dir.is_dir() {
        return Err(format!(
            "Cursor agents source not found: {}",
            source_dir.display()
        ));
    }

    let mut count = 0usize;
    for entry in fs::read_dir(&source_dir).map_err(|e| format!("read agents source: {e}"))? {
        let entry = entry.map_err(|e| format!("read agent entry: {e}"))?;
        let source = entry.path();
        if !source.is_file() {
            continue;
        }
        if source.extension().and_then(|e| e.to_str()) != Some("md") {
            continue;
        }
        let Some(name) = source.file_name() else {
            continue;
        };
        let dest = paths.agents.join(name);
        count += 1;
        if apply {
            fs::create_dir_all(&paths.agents).map_err(|e| format!("create agents dir: {e}"))?;
            backup_file_before_write(&dest, "cursor-agents")?;
            fs::copy(&source, &dest)
                .map_err(|e| format!("copy agent {}: {e}", source.display()))?;
        }
    }

    let verb = if apply { "written" } else { "planned" };
    stdout.push_str(&format!("{label:<18} {verb} {count}\n"));
    Ok(())
}

#[cfg(test)]
fn apply_global_mcp(
    workspace_root: &Path,
    paths: &CursorProfilePaths,
    apply: bool,
    plan: Option<&GlobalProfilePlan>,
    stdout: &mut String,
) -> Result<(), String> {
    ensure_global_write_target(paths, &paths.mcp_config, "mcp")?;
    if apply {
        let serialized = plan
            .ok_or_else(|| "internal error: missing MCP plan".to_string())?
            .mcp_serialized
            .clone();
        if let Some(parent) = paths.mcp_config.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create MCP parent: {e}"))?;
        }
        backup_file_before_write(&paths.mcp_config, "cursor-mcp")?;
        fs::write(&paths.mcp_config, serialized).map_err(|e| format!("write MCP: {e}"))?;
        stdout.push_str("global-mcp          written 1\n");
    } else {
        let status = mcp_diff_status(workspace_root, paths);
        stdout.push_str(&format!("global-mcp          planned {status}\n"));
    }
    Ok(())
}

#[cfg(test)]
fn preflight_global_profile(
    workspace_root: &Path,
    paths: &CursorProfilePaths,
) -> Result<GlobalProfilePlan, String> {
    for (path, label) in [
        (&paths.agents, "agents"),
        (&paths.skills, "skills"),
        (&paths.mcp_config, "mcp"),
        (&paths.permissions, "permissions"),
    ] {
        ensure_global_write_target(paths, path, label)?;
    }

    let agents_source = cursor_root(workspace_root).join("agents");
    if !agents_source.is_dir() {
        return Err(format!(
            "Cursor agents source not found: {}",
            agents_source.display()
        ));
    }

    let recommended = manifest_recommended_skills(workspace_root);
    if recommended.is_empty() {
        return Err("no recommended skills in manifest".into());
    }

    let discovered = discover_workspace_skills(&workspace_root.join("skills"))?;
    for skill in &recommended {
        if !discovered.contains_key(skill) {
            return Err(format!("unknown skill: {skill}"));
        }
    }

    let permissions_cleanup = if paths.permissions.is_file() {
        let status = legacy_permission_cleanup_status(&paths.permissions);
        match status {
            LegacyPermissionCleanupStatus::BlockedInvalidJson => {
                return Err("permissions target invalid JSON".into());
            }
            LegacyPermissionCleanupStatus::BlockedInvalidAllowlist => {
                return Err("existing permissions mcpAllowlist must be an array".into());
            }
            _ => prepare_legacy_permission_cleanup(&paths.permissions)?,
        }
    } else {
        None
    };

    let mcp_template = mcp_template_path(workspace_root);
    let mcp_content =
        fs::read_to_string(&mcp_template).map_err(|e| format!("read MCP template: {e}"))?;
    let mcp_parsed: serde_json::Value = serde_json::from_str(&mcp_content)
        .map_err(|e| format!("MCP template invalid JSON: {e}"))?;
    if json_has_unsafe_literals(&mcp_content) {
        return Err("Playwright MCP template contains unsafe literals".into());
    }
    if mcp_parsed
        .get("mcpServers")
        .and_then(|v| v.get("playwright"))
        .is_none()
    {
        return Err("MCP template missing playwright server".into());
    }

    if paths.mcp_config.is_file() {
        read_mcp_target(&paths.mcp_config)?;
    }

    let (config_path, browsers_path, npx_prefix, output_dir) =
        resolve_playwright_paths(&paths.user_home).ok_or_else(|| {
            "could not resolve Playwright MCP paths for this platform".to_string()
        })?;

    let mcp_serialized = prepare_mcp_merge(
        &mcp_template,
        &paths.mcp_config,
        &config_path,
        &browsers_path,
        &npx_prefix,
        &output_dir,
    )?;

    backup_root()?;

    Ok(GlobalProfilePlan {
        mcp_serialized,
        permissions_cleanup,
    })
}

#[cfg(test)]
fn stage_failure(stage: &str, err: String, stdout: String) -> ProfileRunOutput {
    ProfileRunOutput {
        success: false,
        stdout,
        stderr: format!("{stage}: {err}\n"),
        exit_code: 1,
    }
}

#[cfg(test)]
fn apply_legacy_permission_cleanup(
    paths: &CursorProfilePaths,
    apply: bool,
    plan: Option<&GlobalProfilePlan>,
    stdout: &mut String,
) -> Result<(), String> {
    let status = legacy_permission_cleanup_status(&paths.permissions);
    if apply {
        if let Some(serialized) = plan.and_then(|p| p.permissions_cleanup.clone()) {
            ensure_global_write_target(paths, &paths.permissions, "permissions")?;
            if let Some(parent) = paths.permissions.parent() {
                fs::create_dir_all(parent)
                    .map_err(|e| format!("create permissions parent: {e}"))?;
            }
            backup_file_before_write(&paths.permissions, "cursor-permissions")?;
            fs::write(&paths.permissions, serialized)
                .map_err(|e| format!("write permissions: {e}"))?;
            stdout.push_str("legacy-permissions  written 1\n");
        } else {
            stdout.push_str(&format!("legacy-permissions  {}\n", status.label()));
        }
    } else {
        stdout.push_str(&format!("legacy-permissions  {}\n", status.label()));
    }
    Ok(())
}

#[cfg(test)]
pub fn run_global_profile(
    workspace_root: &Path,
    paths: &CursorProfilePaths,
    apply: bool,
) -> ProfileRunOutput {
    let mut stdout = String::new();

    let plan = if apply {
        match preflight_global_profile(workspace_root, paths) {
            Ok(plan) => Some(plan),
            Err(err) => return stage_failure("preflight", err, stdout),
        }
    } else {
        None
    };

    if let Err(err) = install_agents(workspace_root, paths, apply, "global-agents", &mut stdout) {
        return stage_failure("global-agents", err, stdout);
    }
    if let Err(err) = apply_global_mcp(workspace_root, paths, apply, plan.as_ref(), &mut stdout) {
        return stage_failure("global-mcp", err, stdout);
    }
    if let Err(err) = apply_legacy_permission_cleanup(paths, apply, plan.as_ref(), &mut stdout) {
        return stage_failure("legacy-permissions", err, stdout);
    }

    ProfileRunOutput {
        success: true,
        stdout,
        stderr: String::new(),
        exit_code: 0,
    }
}

/// Run only the Cursor Playwright MCP merge (native Rust only).
pub fn run_global_mcp_only(
    workspace_root: &Path,
    paths: &CursorProfilePaths,
    apply: bool,
) -> ProfileRunOutput {
    let mut stdout = String::new();

    // Preflight
    if let Err(err) = ensure_global_write_target(paths, &paths.mcp_config, "mcp") {
        return ProfileRunOutput {
            success: false,
            stdout,
            stderr: format!("MCP preflight: {err}"),
            exit_code: 1,
        };
    }

    let template_path = mcp_template_path(workspace_root);

    // Resolve Playwright paths
    let (config_path, browsers_path, npx_prefix, output_dir) =
        match resolve_playwright_paths(&paths.user_home) {
            Some(paths) => paths,
            None => {
                return ProfileRunOutput {
                    success: false,
                    stdout,
                    stderr: "could not resolve Playwright MCP paths for this platform".into(),
                    exit_code: 1,
                };
            }
        };

    if apply {
        // Preflight full merge
        let mcp_serialized = match prepare_mcp_merge(
            &template_path,
            &paths.mcp_config,
            &config_path,
            &browsers_path,
            &npx_prefix,
            &output_dir,
        ) {
            Ok(s) => s,
            Err(err) => {
                return ProfileRunOutput {
                    success: false,
                    stdout,
                    stderr: format!("MCP merge preflight: {err}"),
                    exit_code: 1,
                };
            }
        };

        // The setup transaction has already backed the file up; no second copy is made here.
        // Write merged MCP config
        if let Err(e) = crate::safe_filesystem::write_private_regular_file_atomic(
            &paths.mcp_config,
            mcp_serialized.as_bytes(),
            &paths.profile_root,
        ) {
            return ProfileRunOutput {
                success: false,
                stdout,
                stderr: format!("write MCP: {e}"),
                exit_code: 1,
            };
        }
        stdout.push_str("global-mcp          written 1\n");
    } else {
        let status = mcp_diff_status(workspace_root, paths);
        stdout.push_str(&format!("global-mcp          planned {status}\n"));
    }

    ProfileRunOutput {
        success: true,
        stdout,
        stderr: String::new(),
        exit_code: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cursor_profile_paths::cursor_profile_paths_from_root;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_root(name: &str) -> PathBuf {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("aw-cursor-ops-{name}-{nonce}"));
        fs::create_dir_all(&root).expect("temp root");
        root
    }

    fn test_paths(profile_root: &Path) -> CursorProfilePaths {
        cursor_profile_paths_from_root(
            profile_root.parent().unwrap_or(profile_root).to_path_buf(),
            profile_root.to_path_buf(),
        )
    }

    #[cfg(unix)]
    #[test]
    fn cursor_backups_are_owner_only() {
        use crate::test_env::guard;
        use std::os::unix::fs::PermissionsExt;
        let mode_of = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let _lock = guard::lock();
        let _restore = guard::EnvRestore::capture();
        let base = temp_root("private-backup");
        let backups = base.join("backups");
        unsafe { std::env::set_var("RIGGVERK_BACKUP_DIR", &backups) };
        let source = base.join("mcp.json");
        fs::write(&source, "{}").unwrap();

        backup_file_before_write(&source, "cursor-mcp").expect("backup");

        assert_eq!(mode_of(&backups), 0o700);
        let stamp_dir = fs::read_dir(&backups)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert_eq!(mode_of(&stamp_dir), 0o700);
        assert_eq!(mode_of(&stamp_dir.join("cursor-mcp")), 0o700);
        let backup_file = stamp_dir.join("cursor-mcp").join("mcp.json");
        assert_eq!(mode_of(&backup_file), 0o600);
        assert_eq!(fs::read_to_string(&backup_file).unwrap(), "{}");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn backup_timestamp_formats_utc_calendar_dates() {
        assert_eq!(utc_backup_timestamp(0), "19700101-000000");
        assert_eq!(utc_backup_timestamp(951_782_400), "20000229-000000");
        assert_eq!(utc_backup_timestamp(1_700_000_000), "20231114-221320");
        assert_eq!(utc_backup_timestamp(4_102_444_799), "20991231-235959");
    }

    #[test]
    fn unique_backup_dest_never_reuses_an_existing_backup() {
        let root = temp_root("unique-backup");
        let name = std::ffi::OsStr::new("mcp.json");
        let first = unique_backup_dest(&root, "cursor-mcp", name, 1_700_000_000).expect("first");
        assert!(first.starts_with(root.join("20231114-221320")));
        fs::create_dir_all(first.parent().unwrap()).expect("mkdir");
        fs::write(&first, "first").expect("write first");

        let second = unique_backup_dest(&root, "cursor-mcp", name, 1_700_000_000).expect("second");
        assert_ne!(first, second);
        assert!(second.starts_with(root.join("20231114-221321")));
        assert_eq!(fs::read_to_string(&first).expect("first intact"), "first");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_missing_permissions_file_is_not_needed() {
        let root = temp_root("legacy-missing");
        let target = root.join("permissions.json");
        assert_eq!(
            legacy_permission_cleanup_status(&target),
            LegacyPermissionCleanupStatus::NotNeeded
        );
        assert!(prepare_legacy_permission_cleanup(&target)
            .expect("prepare")
            .is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_removes_only_legacy_entry() {
        let root = temp_root("legacy-only");
        let target = root.join("permissions.json");
        fs::write(&target, r#"{"mcpAllowlist":["playwright:*"]}"#).expect("target");
        let serialized = prepare_legacy_permission_cleanup(&target)
            .expect("prepare")
            .expect("change");
        let merged: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        assert!(merged.get("mcpAllowlist").is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_preserves_unrelated_strings() {
        let root = temp_root("legacy-mixed");
        let target = root.join("permissions.json");
        fs::write(
            &target,
            r#"{"mcpAllowlist":["custom:*","playwright:*"],"other":"keep"}"#,
        )
        .expect("target");
        let serialized = prepare_legacy_permission_cleanup(&target)
            .expect("prepare")
            .expect("change");
        let merged: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        let allow = merged
            .get("mcpAllowlist")
            .and_then(|v| v.as_array())
            .expect("allowlist");
        let entries: Vec<&str> = allow.iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(entries, vec!["custom:*"]);
        assert_eq!(merged.get("other").and_then(|v| v.as_str()), Some("keep"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_removes_duplicate_legacy_entries() {
        let root = temp_root("legacy-dup");
        let target = root.join("permissions.json");
        fs::write(
            &target,
            r#"{"mcpAllowlist":["playwright:*","playwright:*","custom:*"]}"#,
        )
        .expect("target");
        let serialized = prepare_legacy_permission_cleanup(&target)
            .expect("prepare")
            .expect("change");
        let merged: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        let allow = merged
            .get("mcpAllowlist")
            .and_then(|v| v.as_array())
            .expect("allowlist");
        let entries: Vec<&str> = allow.iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(entries, vec!["custom:*"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_preserves_non_string_array_values() {
        let root = temp_root("legacy-non-string");
        let target = root.join("permissions.json");
        fs::write(
            &target,
            r#"{"mcpAllowlist":["playwright:*",{"server":"playwright:*"}],"notes":"keep"}"#,
        )
        .expect("target");
        let serialized = prepare_legacy_permission_cleanup(&target)
            .expect("prepare")
            .expect("change");
        let merged: serde_json::Value = serde_json::from_str(&serialized).expect("json");
        let allow = merged
            .get("mcpAllowlist")
            .and_then(|v| v.as_array())
            .expect("allowlist");
        assert_eq!(allow.len(), 1);
        assert!(allow[0].is_object());
        assert_eq!(merged.get("notes").and_then(|v| v.as_str()), Some("keep"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_noop_without_backup() {
        let root = temp_root("legacy-noop");
        let target = root.join("permissions.json");
        fs::write(&target, r#"{"mcpAllowlist":["custom:*"]}"#).expect("target");
        assert_eq!(
            legacy_permission_cleanup_status(&target),
            LegacyPermissionCleanupStatus::Clean
        );
        assert!(prepare_legacy_permission_cleanup(&target)
            .expect("prepare")
            .is_none());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_rejects_invalid_json() {
        let root = temp_root("legacy-bad-json");
        let target = root.join("permissions.json");
        fs::write(&target, "{bad").expect("target");
        assert_eq!(
            legacy_permission_cleanup_status(&target),
            LegacyPermissionCleanupStatus::BlockedInvalidJson
        );
        let err = prepare_legacy_permission_cleanup(&target).expect_err("invalid");
        assert!(err.contains("invalid JSON"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_rejects_non_object_root() {
        let root = temp_root("legacy-bad-root");
        let target = root.join("permissions.json");
        fs::write(&target, r#"["playwright:*"]"#).expect("target");
        assert_eq!(
            legacy_permission_cleanup_status(&target),
            LegacyPermissionCleanupStatus::BlockedInvalidJson
        );
        let err = prepare_legacy_permission_cleanup(&target).expect_err("root");
        assert!(err.contains("object"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn legacy_cleanup_rejects_non_array_mcp_allowlist() {
        let root = temp_root("legacy-bad-allowlist");
        let target = root.join("permissions.json");
        fs::write(&target, r#"{"mcpAllowlist":"playwright:*"}"#).expect("target");
        assert_eq!(
            legacy_permission_cleanup_status(&target),
            LegacyPermissionCleanupStatus::BlockedInvalidAllowlist
        );
        let err = prepare_legacy_permission_cleanup(&target).expect_err("type");
        assert!(err.contains("mcpAllowlist"));
        assert!(err.contains("array"));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn preflight_rejects_non_array_mcp_allowlist_without_writes() {
        let workspace = temp_root("preflight-bad-allowlist-type");
        let profile = temp_root("preflight-bad-allowlist-profile");
        write_minimal_profile_workspace(&workspace);
        fs::write(
            profile.join("mcp.json"),
            r#"{"mcpServers":{"custom":{"command":"node"}}}"#,
        )
        .expect("mcp");
        fs::write(
            profile.join("permissions.json"),
            r#"{"mcpAllowlist":"playwright:*"}"#,
        )
        .expect("permissions");

        let (_guard, _restore) = profile_apply_env(&profile);
        let paths = test_paths(&profile);
        let perms_before =
            fs::read_to_string(profile.join("permissions.json")).expect("perms before");
        let result = run_global_profile(&workspace, &paths, true);
        assert!(!result.success);
        assert!(result.stderr.contains("preflight"));
        assert!(result.stderr.contains("mcpAllowlist"));
        assert!(result.stderr.contains("array"));
        assert!(!profile.join("agents").exists());
        assert!(!profile.join("skills").exists());
        assert_eq!(
            fs::read_to_string(profile.join("permissions.json")).expect("perms after"),
            perms_before
        );
        assert!(!profile.join("backups").exists());
        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&profile);
    }

    #[test]
    fn merge_mcp_preserves_unrelated_servers() {
        let root = temp_root("mcp-merge");
        let template = root.join("playwright.mcp.json");
        let target = root.join("mcp.json");
        fs::write(
            &template,
            include_str!(
                "../../resources/default-workspace/templates/cursor/mcp/playwright.mcp.json"
            ),
        )
        .expect("template");
        fs::write(&target, r#"{"mcpServers":{"custom":{"command":"node"}}}"#).expect("target");

        let serialized = prepare_mcp_merge(
            &template,
            &target,
            &PathBuf::from(r"C:\Users\Example\.config\playwright-mcp\config.json"),
            &PathBuf::from(r"C:\Users\Example\AppData\Local\ms-playwright"),
            &PathBuf::from(r"C:\Users\Example\AppData\Roaming\se.hugrverk.riggverk\npx-prefix"),
            &PathBuf::from(
                r"C:\Users\Example\AppData\Roaming\se.hugrverk.riggverk\playwright-output",
            ),
        )
        .expect("merge");
        fs::write(&target, serialized).expect("write");

        let merged: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&target).expect("read")).expect("json");
        assert!(merged["mcpServers"]["custom"].is_object());
        assert!(merged["mcpServers"]["playwright"].is_object());
        assert_eq!(merged["mcpServers"]["playwright"]["command"], "/bin/sh");
        let args = &merged["mcpServers"]["playwright"]["args"];
        assert_eq!(args[0], "-c");
        assert_eq!(
            args[1],
            crate::commands::cursor_profile::PLAYWRIGHT_NPX_SCRIPT
        );
        assert_eq!(
            args[2],
            r"C:\Users\Example\AppData\Roaming\se.hugrverk.riggverk\npx-prefix"
        );
        assert_eq!(
            args[3],
            r"C:\Users\Example\AppData\Roaming\se.hugrverk.riggverk\playwright-output"
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn apply_writes_only_under_profile_root() {
        let workspace = temp_root("workspace");
        let profile = temp_root("profile");
        fs::create_dir_all(workspace.join("templates/cursor/agents")).expect("agents src");
        fs::write(
            workspace.join("templates/cursor/agents/reviewer.md"),
            "# reviewer",
        )
        .expect("agent");
        fs::write(
            workspace.join("templates/cursor/manifest.json"),
            r#"{"recommended_pinned_skills":["diagnose"]}"#,
        )
        .expect("manifest");
        fs::create_dir_all(workspace.join("skills/diagnose")).expect("skill");
        fs::write(
            workspace.join("skills/diagnose/SKILL.md"),
            "---\nname: diagnose\ndescription: d\n---\n",
        )
        .expect("skill md");
        let mcp_template = workspace.join("templates/cursor/mcp/playwright.mcp.json");
        fs::create_dir_all(mcp_template.parent().expect("mcp parent")).expect("mcp dir");
        fs::write(
            &mcp_template,
            include_str!(
                "../../resources/default-workspace/templates/cursor/mcp/playwright.mcp.json"
            ),
        )
        .expect("mcp template");

        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        let home = profile.parent().unwrap().to_path_buf();
        unsafe {
            std::env::set_var("HOME", home.to_string_lossy().as_ref());
            std::env::set_var(
                "RIGGVERK_BACKUP_DIR",
                profile.join("backups").to_string_lossy().as_ref(),
            );
            std::env::set_var(
                "CURSOR_SKILLS_PATH",
                profile.join("skills").to_string_lossy().as_ref(),
            );
        }

        fs::write(
            profile.join("permissions.json"),
            r#"{"mcpAllowlist":["playwright:*","custom:*"]}"#,
        )
        .expect("existing permissions");

        let paths = test_paths(&profile);
        let result = run_global_profile(&workspace, &paths, true);
        assert!(
            result.success,
            "stderr={} stdout={}",
            result.stderr, result.stdout
        );
        assert!(
            profile
                .join("backups")
                .read_dir()
                .map(|mut d| d.next().is_some())
                .unwrap_or(false),
            "expected backup before legacy permissions cleanup"
        );
        let perms: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(profile.join("permissions.json")).expect("perms"),
        )
        .expect("json");
        let allow = perms
            .get("mcpAllowlist")
            .and_then(|v| v.as_array())
            .expect("allowlist");
        let entries: Vec<&str> = allow.iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(entries, vec!["custom:*"]);
        assert!(profile.join("agents/reviewer.md").is_file());
        assert!(profile.join("mcp.json").is_file());
        assert!(profile.join("permissions.json").is_file());

        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&profile);
    }

    fn write_minimal_profile_workspace(workspace: &Path) {
        fs::create_dir_all(workspace.join("templates/cursor/agents")).expect("agents src");
        fs::write(
            workspace.join("templates/cursor/agents/reviewer.md"),
            "# reviewer",
        )
        .expect("agent");
        fs::write(
            workspace.join("templates/cursor/manifest.json"),
            r#"{"recommended_pinned_skills":["diagnose"]}"#,
        )
        .expect("manifest");
        fs::create_dir_all(workspace.join("skills/diagnose")).expect("skill");
        fs::write(
            workspace.join("skills/diagnose/SKILL.md"),
            "---\nname: diagnose\ndescription: d\n---\n",
        )
        .expect("skill md");
        let mcp_template = workspace.join("templates/cursor/mcp/playwright.mcp.json");
        fs::create_dir_all(mcp_template.parent().expect("mcp parent")).expect("mcp dir");
        fs::write(
            &mcp_template,
            include_str!(
                "../../resources/default-workspace/templates/cursor/mcp/playwright.mcp.json"
            ),
        )
        .expect("mcp template");
    }

    #[test]
    fn preflight_rejects_missing_skill_before_writes() {
        let workspace = temp_root("preflight-missing-skill");
        let profile = temp_root("preflight-missing-profile");
        write_minimal_profile_workspace(&workspace);
        fs::remove_dir_all(workspace.join("skills/diagnose")).expect("remove skill");
        fs::write(
            profile.join("mcp.json"),
            r#"{"mcpServers":{"custom":{"command":"node"}}}"#,
        )
        .expect("mcp");
        fs::write(
            profile.join("permissions.json"),
            r#"{"mcpAllowlist":["custom:*"]}"#,
        )
        .expect("permissions");

        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        unsafe {
            std::env::set_var("HOME", profile.parent().unwrap());
            std::env::set_var(
                "RIGGVERK_BACKUP_DIR",
                profile.join("backups").to_string_lossy().as_ref(),
            );
            std::env::set_var(
                "CURSOR_SKILLS_PATH",
                profile.join("skills").to_string_lossy().as_ref(),
            );
        }

        let paths = test_paths(&profile);
        let mcp_before = fs::read_to_string(profile.join("mcp.json")).expect("mcp before");
        let perms_before =
            fs::read_to_string(profile.join("permissions.json")).expect("perms before");
        let result = run_global_profile(&workspace, &paths, true);
        assert!(!result.success);
        assert!(result.stderr.contains("preflight"));
        assert!(result.stderr.contains("recommended skills"));
        assert!(!profile.join("agents").exists());
        assert_eq!(
            fs::read_to_string(profile.join("mcp.json")).expect("mcp after"),
            mcp_before
        );
        assert_eq!(
            fs::read_to_string(profile.join("permissions.json")).expect("perms after"),
            perms_before
        );
        assert!(!profile.join("backups").exists());
        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&profile);
    }

    #[test]
    fn execution_failure_stops_before_later_stages() {
        let workspace = temp_root("exec-stop");
        let profile = temp_root("exec-stop-profile");
        write_minimal_profile_workspace(&workspace);
        fs::write(profile.join("agents"), "block agents directory").expect("block agents");
        fs::write(
            profile.join("mcp.json"),
            r#"{"mcpServers":{"custom":{"command":"node"}}}"#,
        )
        .expect("mcp");
        fs::write(
            profile.join("permissions.json"),
            r#"{"mcpAllowlist":["custom:*"]}"#,
        )
        .expect("permissions");

        let _guard = crate::test_env::guard::lock();
        let _restore = crate::test_env::guard::EnvRestore::capture();
        unsafe {
            std::env::set_var("HOME", profile.parent().unwrap());
            std::env::set_var(
                "RIGGVERK_BACKUP_DIR",
                profile.join("backups").to_string_lossy().as_ref(),
            );
            std::env::set_var(
                "CURSOR_SKILLS_PATH",
                profile.join("skills").to_string_lossy().as_ref(),
            );
        }

        let paths = test_paths(&profile);
        let mcp_before = fs::read_to_string(profile.join("mcp.json")).expect("mcp before");
        let perms_before =
            fs::read_to_string(profile.join("permissions.json")).expect("perms before");
        let result = run_global_profile(&workspace, &paths, true);
        assert!(!result.success);
        assert!(result.stderr.contains("global-agents"));
        assert!(!result.stderr.contains("global-mcp"));
        assert!(!result.stderr.contains("legacy-permissions"));
        assert_eq!(
            fs::read_to_string(profile.join("mcp.json")).expect("mcp after"),
            mcp_before
        );
        assert_eq!(
            fs::read_to_string(profile.join("permissions.json")).expect("perms after"),
            perms_before
        );
        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&profile);
    }

    #[test]
    fn ensure_global_write_target_rejects_outside_profile_root() {
        let profile = temp_root("profile-guard");
        let paths = test_paths(&profile);
        let outside = profile.parent().unwrap().join("outside.json");
        let err = ensure_global_write_target(&paths, &outside, "mcp").expect_err("outside");
        assert!(err.contains("non-allowlisted"));
        let _ = fs::remove_dir_all(&profile);
    }

    fn profile_apply_env(
        profile: &Path,
    ) -> (
        std::sync::MutexGuard<'static, ()>,
        crate::test_env::guard::EnvRestore,
    ) {
        let guard = crate::test_env::guard::lock();
        let restore = crate::test_env::guard::EnvRestore::capture();
        unsafe {
            std::env::set_var("HOME", profile.parent().unwrap());
            std::env::set_var(
                "RIGGVERK_BACKUP_DIR",
                profile.join("backups").to_string_lossy().as_ref(),
            );
            std::env::remove_var("CURSOR_SKILLS_PATH");
        }
        (guard, restore)
    }

    #[test]
    fn preflight_rejects_invalid_existing_mcp_json() {
        let workspace = temp_root("preflight-bad-mcp");
        let profile = temp_root("preflight-bad-mcp-profile");
        write_minimal_profile_workspace(&workspace);
        fs::write(profile.join("mcp.json"), "{not json").expect("bad mcp");
        fs::write(
            profile.join("permissions.json"),
            r#"{"mcpAllowlist":["custom:*"]}"#,
        )
        .expect("permissions");

        let (_guard, _restore) = profile_apply_env(&profile);
        let paths = test_paths(&profile);
        let mcp_before = fs::read_to_string(profile.join("mcp.json")).expect("mcp before");
        let result = run_global_profile(&workspace, &paths, true);
        assert!(!result.success);
        assert!(result.stderr.contains("preflight"));
        assert!(result.stderr.contains("MCP target invalid JSON"));
        assert!(!profile.join("agents").exists());
        assert!(!profile.join("skills").exists());
        assert_eq!(
            fs::read_to_string(profile.join("mcp.json")).expect("mcp after"),
            mcp_before
        );
        assert!(!profile.join("backups").exists());
        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&profile);
    }

    #[test]
    fn preflight_rejects_invalid_existing_permissions_json() {
        let workspace = temp_root("preflight-bad-perms");
        let profile = temp_root("preflight-bad-perms-profile");
        write_minimal_profile_workspace(&workspace);
        fs::write(
            profile.join("mcp.json"),
            r#"{"mcpServers":{"custom":{"command":"node"}}}"#,
        )
        .expect("mcp");
        fs::write(profile.join("permissions.json"), "{bad").expect("bad perms");

        let (_guard, _restore) = profile_apply_env(&profile);
        let paths = test_paths(&profile);
        let perms_before =
            fs::read_to_string(profile.join("permissions.json")).expect("perms before");
        let result = run_global_profile(&workspace, &paths, true);
        assert!(!result.success);
        assert!(result.stderr.contains("preflight"));
        assert!(result.stderr.contains("permissions target invalid JSON"));
        assert!(!profile.join("agents").exists());
        assert!(!profile.join("skills").exists());
        assert_eq!(
            fs::read_to_string(profile.join("permissions.json")).expect("perms after"),
            perms_before
        );
        assert!(!profile.join("backups").exists());
        let _ = fs::remove_dir_all(&workspace);
        let _ = fs::remove_dir_all(&profile);
    }
}
