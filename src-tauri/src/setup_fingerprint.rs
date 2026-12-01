//! Preview fingerprint digests for setup artifacts.
//!
//! Source and installed managed digests are computed independently so preview
//! integrity detects divergence on either side.

use std::fs;
use std::path::{Path, PathBuf};

use crate::artifact_registry::{ArtifactId, ArtifactKind};
use crate::commands::cursor_profile::cursor_root;
use crate::commands::{
    extract_managed_codex_config, extract_managed_opencode_config, render_expected_opencode_config,
    with_recorded_role_models, without_user_role_models, AppRoleModels,
};
use crate::skill_sources::SourceRoot;
pub const ABSENT_DIGEST: &str = crate::stable_digest::ABSENT;

fn hash_bytes(bytes: &[u8]) -> String {
    crate::stable_digest::bytes(bytes)
}

fn hash_file(path: &Path) -> Result<String, String> {
    crate::stable_digest::file(path)
}

/// Hash a file path for workspace managed-state records.
pub fn hash_file_path(path: &Path) -> Result<String, String> {
    hash_file(path)
}

/// Hash JSON with object keys sorted at every level.
///
/// serde_json keeps insertion order (`preserve_order`), but digests stored in managed
/// state predate that and were computed over sorted keys. Sorting keeps those records
/// valid; semantic key order (OpenCode `permission`) is checked separately at plan time.
fn hash_json_value(value: &serde_json::Value) -> Result<String, String> {
    let canonical =
        serde_json::to_string(&sorted_json(value)).map_err(|e| format!("serialize json: {e}"))?;
    Ok(hash_bytes(canonical.as_bytes()))
}

fn sorted_json(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by_key(|(key, _)| *key);
            serde_json::Value::Object(
                entries
                    .into_iter()
                    .map(|(key, child)| (key.clone(), sorted_json(child)))
                    .collect(),
            )
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(sorted_json).collect())
        }
        other => other.clone(),
    }
}

fn hash_toml_value(value: &toml::Value) -> String {
    hash_bytes(value.to_string().as_bytes())
}

fn artifact_kind(artifact: &ArtifactId) -> ArtifactKind {
    match artifact {
        ArtifactId::WorkspaceFile(_) => ArtifactKind::RulesFile,
        ArtifactId::CodexLegacySkill(_) | ArtifactId::SkillFile(_) => ArtifactKind::SkillFile,
        ArtifactId::OpenCodeConfig | ArtifactId::CodexConfig => ArtifactKind::ConfigFile,
        ArtifactId::OpenCodeTui => ArtifactKind::TuiConfig,
        ArtifactId::ClaudeSettings => ArtifactKind::ClaudeSettings,
        ArtifactId::OpenCodePlaywrightMcp => ArtifactKind::McpConfig,
        ArtifactId::OpenCodeRules
        | ArtifactId::CodexRules
        | ArtifactId::ClaudeRules
        | ArtifactId::HarnessRules(_) => ArtifactKind::RulesFile,
        ArtifactId::OpenCodeAgent(_)
        | ArtifactId::CodexAgent(_)
        | ArtifactId::ClaudeAgent(_)
        | ArtifactId::CursorAgent(_) => ArtifactKind::AgentFile,
        ArtifactId::OpenCodeSkill(_)
        | ArtifactId::CodexSkill(_)
        | ArtifactId::ClaudeSkill(_)
        | ArtifactId::CursorSkill(_) => ArtifactKind::SkillFile,
        ArtifactId::CursorMcp | ArtifactId::HarnessMcp(_) => ArtifactKind::McpConfig,
    }
}

fn require_source_path<R: SourceRoot + ?Sized>(
    artifact: &ArtifactId,
    sources: &R,
) -> Result<PathBuf, String> {
    artifact
        .resolve_source(sources)
        .ok_or_else(|| format!("no canonical source for artifact {:?}", artifact))
}

fn opencode_playwright_mcp_dest(home: &Path) -> PathBuf {
    crate::commands::cursor_profile::default_playwright_mcp_config_path(home)
}

fn resolve_playwright_paths(home: &Path) -> Result<(PathBuf, PathBuf, PathBuf, PathBuf), String> {
    let browsers = crate::commands::cursor_profile::resolve_playwright_browsers_path(home)
        .ok_or_else(|| "cannot resolve PLAYWRIGHT_BROWSERS_PATH".to_string())?;
    let config = crate::commands::cursor_profile::default_playwright_mcp_config_path(home);
    let npx_prefix = crate::commands::cursor_profile::npx_prefix_path(home)
        .ok_or_else(|| "cannot resolve the npx prefix folder".to_string())?;
    let output = crate::commands::cursor_profile::playwright_output_path(home)
        .ok_or_else(|| "cannot resolve the Playwright output folder".to_string())?;
    Ok((config, browsers, npx_prefix, output))
}

fn cursor_playwright_projection_from_template(
    workspace_root: &Path,
    home: &Path,
) -> Result<serde_json::Value, String> {
    let template_path = cursor_root(workspace_root).join("mcp/playwright.mcp.json");
    let template_content =
        fs::read_to_string(&template_path).map_err(|e| format!("read cursor mcp template: {e}"))?;
    let template_parsed: serde_json::Value = serde_json::from_str(&template_content)
        .map_err(|e| format!("parse cursor mcp template: {e}"))?;
    let (config_path, browsers_path, npx_prefix, output_dir) = resolve_playwright_paths(home)?;
    template_parsed
        .get("mcpServers")
        .and_then(|v| v.get("playwright"))
        .cloned()
        .map(|value| {
            crate::commands::cursor_profile::transform_playwright_template_value(
                &value,
                &config_path.to_string_lossy(),
                &browsers_path.to_string_lossy(),
                &npx_prefix.to_string_lossy(),
                &output_dir.to_string_lossy(),
            )
        })
        .ok_or_else(|| "cursor mcp template missing playwright entry".into())
}

/// The Playwright entry a light harness's MCP file is meant to hold.
fn harness_mcp_entry(
    artifact: &ArtifactId,
    bundled_root: &Path,
    home: &Path,
) -> Result<serde_json::Value, String> {
    let ArtifactId::HarnessMcp(harness) = artifact else {
        return Err(format!("not an MCP entry: {artifact:?}"));
    };
    let spec = harness
        .mcp()
        .ok_or_else(|| "the light harness descriptor is unavailable".to_string())?;
    crate::light_mcp::expected_entry(spec, bundled_root, home)
}

/// Digest of the managed entry of a light harness's MCP file: the entry's, [`ABSENT_DIGEST`] when
/// there is no file or no entry, and a fixed digest per refusal for a file the app does not edit
/// (nothing of its text goes in, and such a file is never written).
fn harness_mcp_digest_from_path(artifact: &ArtifactId, path: &Path) -> Result<String, String> {
    let ArtifactId::HarnessMcp(harness) = artifact else {
        return Err(format!("not an MCP entry: {artifact:?}"));
    };
    let spec = harness
        .mcp()
        .ok_or_else(|| "the light harness descriptor is unavailable".to_string())?;
    match crate::light_mcp::read(path, spec) {
        Ok(None) => Ok(ABSENT_DIGEST.into()),
        Ok(Some(document)) => match document.entry(spec) {
            Some(entry) => hash_json_value(entry),
            None => Ok(ABSENT_DIGEST.into()),
        },
        Err(refusal) => Ok(hash_bytes(
            format!("unusable-mcp-file:{refusal:?}").as_bytes(),
        )),
    }
}

/// Digest of the managed keys of a `tui.json`: [`ABSENT_DIGEST`] when there is no file, and a
/// fixed digest per refusal for a file the app does not edit (nothing of its text goes in, and
/// such a file is never written).
fn tui_digest_from_path(path: &Path) -> Result<String, String> {
    let keys = crate::opencode_tui::managed_keys()?;
    match crate::opencode_tui::read(path) {
        Ok(None) => Ok(ABSENT_DIGEST.into()),
        Ok(Some(config)) => hash_json_value(&serde_json::Value::Object(
            crate::opencode_tui::managed_projection(&config, keys),
        )),
        Err(refusal) => Ok(hash_bytes(
            format!("unusable-tui-file:{refusal:?}").as_bytes(),
        )),
    }
}

/// The source digest of `settings.json`: the digest of the two attribution values. A record whose
/// `hash` is this owns both (see `claude_settings::owned_with_legacy`).
pub fn claude_settings_attribution_digest() -> Result<String, String> {
    hash_json_value(&serde_json::Value::Object(
        crate::claude_settings::managed_values(),
    ))
}

/// Digest of the managed values of a `settings.json`: [`ABSENT_DIGEST`] when there is no file,
/// and a fixed digest per refusal for a file the app does not edit (nothing of its text goes in,
/// and such a file is never written).
fn claude_settings_digest_from_path(path: &Path) -> Result<String, String> {
    match crate::claude_settings::read(path) {
        Ok(None) => Ok(ABSENT_DIGEST.into()),
        Ok(Some(config)) => hash_json_value(&serde_json::Value::Object(
            crate::claude_settings::managed_projection(&config),
        )),
        Err(refusal) => Ok(hash_bytes(
            format!("unusable-claude-settings-file:{refusal:?}").as_bytes(),
        )),
    }
}

/// Digest of the managed projection of a Codex config.
pub fn codex_managed_digest(config: &toml::Value) -> String {
    hash_toml_value(&extract_managed_codex_config(config))
}

/// The digest of what an apply makes of `artifact`: [`artifact_source_digest`], except for the
/// Codex config, where the keys the user keeps are substituted into the template first (see
/// [`crate::codex_config_keep`]). It must be used wherever the source side is compared with the
/// installed side, so plans, fingerprints and ownership records agree on what "current" means.
/// `bundled_root` holds the template; `runtime_root` is the workspace folder that records the
/// choice. The version of the bundle is not such a place: it stays the plain template's.
pub fn artifact_effective_source_digest<R: SourceRoot + ?Sized>(
    artifact: &ArtifactId,
    bundled_root: &R,
    runtime_root: &Path,
    home: &Path,
) -> Result<String, String> {
    if artifact != &ArtifactId::CodexConfig {
        return artifact_source_digest(artifact, bundled_root, home);
    }
    let source = require_source_path(artifact, bundled_root)?;
    let source_str = fs::read_to_string(&source).map_err(|e| format!("read codex source: {e}"))?;
    let template: toml::Value = source_str
        .parse()
        .map_err(|_| "the bundled Codex config is not valid TOML".to_string())?;
    // The choice applies to the installed file; one that is absent or unreadable keeps nothing.
    let installed = artifact
        .resolve_dest(home, runtime_root)
        .ok()
        .and_then(|dest| read_user_config(&dest, "Codex config.toml").ok())
        .and_then(|raw| raw.parse::<toml::Value>().ok());
    let effective = match installed {
        Some(installed) => {
            crate::codex_config_keep::assess(Some(runtime_root), home, &installed, &template)
                .effective
        }
        None => template,
    };
    Ok(codex_managed_digest(&effective))
}

/// Hash canonical source content for an artifact. Missing source is an error.
pub fn artifact_source_digest<R: SourceRoot + ?Sized>(
    artifact: &ArtifactId,
    sources: &R,
    home: &Path,
) -> Result<String, String> {
    let workspace_root = sources.bundle();
    if artifact.is_rules_block() {
        // The bundled base with the packs' routing: what an install puts into the block.
        let text = crate::pack_routing::rules_source_text(artifact, sources)?;
        return Ok(crate::rules_block::body_digest(&text));
    }
    match artifact_kind(artifact) {
        ArtifactKind::RulesFile | ArtifactKind::AgentFile
            if matches!(artifact, ArtifactId::WorkspaceFile(_)) =>
        {
            let source = require_source_path(artifact, sources)?;
            hash_file(&source)
        }
        ArtifactKind::RulesFile | ArtifactKind::AgentFile => {
            let source = require_source_path(artifact, sources)?;
            hash_file(&source)
        }
        ArtifactKind::SkillFile => {
            let source = require_source_path(artifact, sources)?;
            hash_file(&source)
        }
        ArtifactKind::ConfigFile if artifact == &ArtifactId::OpenCodeConfig => {
            let source = require_source_path(artifact, sources)?;
            let template_str =
                fs::read_to_string(&source).map_err(|e| format!("read opencode source: {e}"))?;
            let template_json: serde_json::Value = serde_json::from_str(&template_str)
                .map_err(|_| "the bundled OpenCode config is not valid JSON".to_string())?;
            let rendered = render_expected_opencode_config(&template_json, home)
                .ok_or_else(|| "cannot render expected opencode config".to_string())?;
            hash_json_value(&extract_managed_opencode_config(&rendered))
        }
        ArtifactKind::ConfigFile if artifact == &ArtifactId::CodexConfig => {
            let source = require_source_path(artifact, sources)?;
            let source_str =
                fs::read_to_string(&source).map_err(|e| format!("read codex source: {e}"))?;
            let source_toml: toml::Value = source_str
                .parse()
                .map_err(|_| "the bundled Codex config is not valid TOML".to_string())?;
            Ok(codex_managed_digest(&source_toml))
        }
        ArtifactKind::TuiConfig => {
            let source = require_source_path(artifact, sources)?;
            let keys = crate::opencode_tui::managed_keys()?;
            let template = crate::opencode_tui::bundled(&source)?;
            hash_json_value(&serde_json::Value::Object(
                crate::opencode_tui::managed_projection(&template, keys),
            ))
        }
        // The managed values are constants of the app: there is no bundled file.
        ArtifactKind::ClaudeSettings => claude_settings_attribution_digest(),
        ArtifactKind::McpConfig if artifact == &ArtifactId::OpenCodePlaywrightMcp => {
            let source = require_source_path(artifact, sources)?;
            hash_file(&source)
        }
        ArtifactKind::McpConfig if artifact == &ArtifactId::CursorMcp => {
            let projection = cursor_playwright_projection_from_template(workspace_root, home)?;
            hash_json_value(&projection)
        }
        ArtifactKind::McpConfig if matches!(artifact, ArtifactId::HarnessMcp(_)) => {
            hash_json_value(&harness_mcp_entry(artifact, workspace_root, home)?)
        }
        _ => Err(format!(
            "unsupported artifact for source digest: {:?}",
            artifact
        )),
    }
}

/// Largest user config (`opencode.json`, `config.toml`, `mcp.json`) a preview reads.
pub(crate) const MAX_USER_CONFIG_BYTES: u64 = 1024 * 1024;

/// The text of a user config of at most [`MAX_USER_CONFIG_BYTES`]; never reads more than one byte
/// past it. `what` names the file in the fixed-phrase error.
pub(crate) fn read_user_config(path: &Path, what: &str) -> Result<String, String> {
    use std::io::Read;
    let file = fs::File::open(path).map_err(|_| format!("cannot read the {what}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_USER_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| format!("cannot read the {what}"))?;
    if bytes.len() as u64 > MAX_USER_CONFIG_BYTES {
        return Err(format!("the {what} is larger than 1 MiB"));
    }
    String::from_utf8(bytes).map_err(|_| format!("the {what} is not valid UTF-8"))
}

/// Hash managed content from an on-disk artifact path (backup or installed). `workspace_root`
/// and `home` say which role models of `opencode.json` are the app's (see [`AppRoleModels`]).
pub fn artifact_installed_managed_digest_from_path(
    artifact: &ArtifactId,
    path: &Path,
    workspace_root: &Path,
    home: &Path,
) -> Result<String, String> {
    if artifact.is_rules_block() {
        // The block body when the file has one; a pre-block file or an
        // unparsable one digests as a whole so the plan still sees changes.
        if !path.is_file() {
            return Ok(ABSENT_DIGEST.into());
        }
        crate::path_safety::reject_symlink(path, "rules file")?;
        if fs::metadata(path)
            .is_ok_and(|meta| meta.len() > crate::rules_block::MAX_RULES_FILE_BYTES)
        {
            return hash_file(path);
        }
        let bytes = fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        return Ok(crate::rules_block::installed_managed_digest(&bytes));
    }
    match artifact_kind(artifact) {
        ArtifactKind::RulesFile | ArtifactKind::AgentFile => {
            if path.is_file() {
                hash_file(path)
            } else {
                Ok(ABSENT_DIGEST.into())
            }
        }
        ArtifactKind::TuiConfig => tui_digest_from_path(path),
        ArtifactKind::ClaudeSettings => claude_settings_digest_from_path(path),
        ArtifactKind::SkillFile => {
            if path.is_file() {
                hash_file(path)
            } else {
                Ok(ABSENT_DIGEST.into())
            }
        }
        ArtifactKind::ConfigFile if artifact == &ArtifactId::OpenCodeConfig => {
            match opencode_managed_projection(path, workspace_root, home)? {
                Some(projection) => hash_json_value(&projection),
                None => Ok(ABSENT_DIGEST.into()),
            }
        }
        ArtifactKind::ConfigFile if artifact == &ArtifactId::CodexConfig => {
            if !path.is_file() {
                return Ok(ABSENT_DIGEST.into());
            }
            let installed_str = read_user_config(path, "Codex config.toml")?;
            let installed_toml: toml::Value = installed_str
                .parse()
                .map_err(|_| "the Codex config.toml is not valid TOML".to_string())?;
            Ok(hash_toml_value(&extract_managed_codex_config(
                &installed_toml,
            )))
        }
        ArtifactKind::McpConfig if artifact == &ArtifactId::OpenCodePlaywrightMcp => {
            if path.is_file() {
                hash_file(path)
            } else {
                Ok(ABSENT_DIGEST.into())
            }
        }
        ArtifactKind::McpConfig if artifact == &ArtifactId::CursorMcp => {
            if !path.is_file() {
                return Ok(ABSENT_DIGEST.into());
            }
            let content = read_user_config(path, "Cursor mcp.json")?;
            let parsed: serde_json::Value = serde_json::from_str(&content)
                .map_err(|_| "the Cursor mcp.json is not valid JSON".to_string())?;
            match parsed.get("mcpServers").and_then(|v| v.get("playwright")) {
                Some(projection) => hash_json_value(projection),
                None => Ok(ABSENT_DIGEST.into()),
            }
        }
        ArtifactKind::McpConfig if matches!(artifact, ArtifactId::HarnessMcp(_)) => {
            harness_mcp_digest_from_path(artifact, path)
        }
        _ => Err(format!(
            "unsupported artifact for managed digest from path: {:?}",
            artifact
        )),
    }
}

/// Hash installed managed content. Missing installed artifact returns [`ABSENT_DIGEST`].
pub fn artifact_installed_managed_digest(
    artifact: &ArtifactId,
    workspace_root: &Path,
    home: &Path,
) -> Result<String, String> {
    let dest = artifact.resolve_dest(home, workspace_root)?;
    if artifact == &ArtifactId::OpenCodePlaywrightMcp {
        let playwright_dest = opencode_playwright_mcp_dest(home);
        return artifact_installed_managed_digest_from_path(
            artifact,
            &playwright_dest,
            workspace_root,
            home,
        );
    }
    artifact_installed_managed_digest_from_path(artifact, &dest, workspace_root, home)
}

/// The managed keys of the `opencode.json` at `path` as the managed digest covers them, or `None`
/// when there is no file.
fn opencode_managed_projection(
    path: &Path,
    workspace_root: &Path,
    home: &Path,
) -> Result<Option<serde_json::Value>, String> {
    if !path.is_file() {
        return Ok(None);
    }
    let installed_json = read_opencode_config(path)?;
    // The user's own role models are not the app's: they never count as drift.
    let app = AppRoleModels::load(Some(workspace_root), home);
    let template_path =
        crate::setup_roots::bundled_root_for(workspace_root)?.join("templates/opencode.json");
    let template = read_opencode_config(&template_path)?;
    let expected = render_expected_opencode_config(&template, home)
        .ok_or_else(|| "cannot render expected opencode config".to_string())?;
    let mut projection =
        extract_managed_opencode_config(&without_user_role_models(&installed_json, &app));
    if let Some(object) = projection.as_object_mut() {
        for key in ["model", "small_model"] {
            if expected.get(key).is_none() {
                object.shift_remove(key);
            }
        }
    }
    Ok(Some(projection))
}

/// Digest of the managed keys of the installed `opencode.json` with the keys inside every managed
/// value in the order the file holds them ([`ABSENT_DIGEST`] when there is no file); `None` for
/// every other artifact. OpenCode reads `permission` rules in key order, which the sorted managed
/// digest cannot see. The managed keys themselves come in a fixed order, so moving one among the
/// file's other keys leaves the digest as it is.
pub fn artifact_installed_ordered_managed_digest(
    artifact: &ArtifactId,
    workspace_root: &Path,
    home: &Path,
) -> Result<Option<String>, String> {
    if artifact != &ArtifactId::OpenCodeConfig {
        return Ok(None);
    }
    let dest = artifact.resolve_dest(home, workspace_root)?;
    let digest = match opencode_managed_projection(&dest, workspace_root, home)? {
        Some(projection) => serde_json::to_string(&projection)
            .map(|text| hash_bytes(text.as_bytes()))
            .map_err(|e| format!("serialize json: {e}"))?,
        None => ABSENT_DIGEST.into(),
    };
    Ok(Some(digest))
}

fn read_opencode_config(path: &Path) -> Result<serde_json::Value, String> {
    let installed_str = read_user_config(path, "OpenCode opencode.json")?;
    serde_json::from_str(&installed_str)
        .map_err(|_| "the OpenCode opencode.json is not valid JSON".to_string())
}

/// The hash a record of `opencode.json` keeps of `config`: its managed projection.
#[cfg(test)]
pub(crate) fn opencode_projection_hash_for_tests(config: &serde_json::Value) -> String {
    hash_json_value(&extract_managed_opencode_config(config)).expect("hash")
}

/// Whether the record of `opencode.json` still holds for the installed file although its
/// managed digest differs: a record from an older version digested every role model, and a role
/// model the user changed after the override stopped pinning it is theirs now, not a change of
/// what the app manages.
pub(crate) fn opencode_record_holds(workspace_root: &Path, home: &Path, recorded: &str) -> bool {
    let Some(installed) = ArtifactId::OpenCodeConfig
        .resolve_dest(home, workspace_root)
        .ok()
        .and_then(|dest| read_opencode_config(&dest).ok())
    else {
        return false;
    };
    let app = AppRoleModels::load(Some(workspace_root), home);
    let holds = |config: &serde_json::Value| {
        hash_json_value(&extract_managed_opencode_config(config)).is_ok_and(|d| d == recorded)
    };
    let normalized = without_user_role_models(&with_recorded_role_models(&installed, &app), &app);
    if holds(&installed) || holds(&normalized) {
        return true;
    }
    // Older records included the two shipped defaults. Reconstruct only absent-from-template
    // keys, so changing a now-user-owned model does not make an unrelated update conflict.
    let expected = crate::setup_roots::bundled_root_for(workspace_root)
        .ok()
        .and_then(|root| read_opencode_config(&root.join("templates/opencode.json")).ok())
        .and_then(|template| render_expected_opencode_config(&template, home));
    let Some(expected) = expected else {
        return false;
    };
    let legacy = [
        ("model", "opencode-go/glm-5.2"),
        ("small_model", "opencode-go/deepseek-v4.1-flash"),
    ];
    for mask in 1..4 {
        let mut candidate = normalized.clone();
        let Some(object) = candidate.as_object_mut() else {
            return false;
        };
        for (index, (key, value)) in legacy.iter().enumerate() {
            if mask & (1 << index) != 0 && expected.get(*key).is_none() {
                object.insert((*key).into(), serde_json::Value::String((*value).into()));
            }
        }
        if holds(&candidate) {
            return true;
        }
    }
    false
}

/// Hash installed full-file or full-directory content for rollback safety.
pub fn artifact_installed_full_digest(
    artifact: &ArtifactId,
    workspace_root: &Path,
    home: &Path,
) -> Result<String, String> {
    let dest = artifact.resolve_dest(home, workspace_root)?;
    match artifact_kind(artifact) {
        ArtifactKind::SkillFile => {
            if dest.is_file() {
                hash_file(&dest)
            } else {
                Ok(ABSENT_DIGEST.into())
            }
        }
        ArtifactKind::ConfigFile
        | ArtifactKind::TuiConfig
        | ArtifactKind::ClaudeSettings
        | ArtifactKind::RulesFile
        | ArtifactKind::AgentFile
        | ArtifactKind::McpConfig => {
            if dest.is_file() {
                hash_file(&dest)
            } else {
                Ok(ABSENT_DIGEST.into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_digest_ignores_key_order_at_every_level() {
        let sorted: serde_json::Value =
            serde_json::from_str(r#"{"a":1,"permission":{"bash":{"*":"ask","rm *":"deny"}}}"#)
                .unwrap();
        let reordered: serde_json::Value =
            serde_json::from_str(r#"{"permission":{"bash":{"rm *":"deny","*":"ask"}},"a":1}"#)
                .unwrap();
        assert_eq!(
            hash_json_value(&sorted).unwrap(),
            hash_json_value(&reordered).unwrap()
        );
        // Records written before `preserve_order` hashed the sorted serialization.
        assert_eq!(
            hash_json_value(&reordered).unwrap(),
            hash_bytes(br#"{"a":1,"permission":{"bash":{"*":"ask","rm *":"deny"}}}"#)
        );
    }
    use crate::artifact_registry::{ArtifactId, SkillName};
    use crate::setup_lifecycle::SetupSurfaceId;
    use crate::setup_transaction;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp(label: &str) -> PathBuf {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir().join(format!("aw-fp-{label}-{n}"))
    }

    fn write(path: &Path, content: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, content).unwrap();
    }

    fn overwrite_same_length(path: &Path, content: &str) {
        let meta = fs::metadata(path).unwrap();
        let mtime = meta.modified().unwrap();
        assert_eq!(meta.len(), content.len() as u64);
        fs::write(path, content).unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(mtime)
            .unwrap();
        assert_eq!(fs::metadata(path).unwrap().modified().unwrap(), mtime);
    }

    fn fp_for_rules(ws: &Path, home: &Path) -> String {
        setup_transaction::compute_plan_fingerprint(
            ws,
            &[SetupSurfaceId::OpenCodeRules],
            &setup_transaction::plan_artifacts_for_surfaces(
                &[SetupSurfaceId::OpenCodeRules],
                ws,
                home,
            )
            .unwrap(),
            home,
        )
        .unwrap()
    }

    #[test]
    fn source_and_installed_digests_differ_for_diverged_rule() {
        let home = temp("rule-div-home");
        let ws = temp("rule-div-ws");
        write(&ws.join("templates/sync/opencode-rules.md"), "source-a");
        write(&home.join(".config/opencode/AGENTS.md"), "installed-b");
        let artifact = ArtifactId::OpenCodeRules;
        let src = artifact_source_digest(&artifact, &ws, &home).unwrap();
        let inst = artifact_installed_managed_digest(&artifact, &ws, &home).unwrap();
        assert_ne!(src, inst);
    }

    #[test]
    fn fingerprint_ignores_runtime_files_that_shadow_bundled_sources() {
        // Holds the env lock: a test that moves XDG_CONFIG_HOME mid-way changes the digests.
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("rule-src-home");
        let ws = temp("rule-src-ws");
        write(&ws.join("templates/sync/opencode-rules.md"), "v1");
        write(&home.join(".config/opencode/AGENTS.md"), "v1");
        let fp1 = fp_for_rules(&ws, &home);
        write(&ws.join("templates/sync/opencode-rules.md"), "v2");
        let fp2 = fp_for_rules(&ws, &home);
        assert_eq!(fp1, fp2);
    }

    #[test]
    fn fingerprint_changes_when_installed_rule_changes() {
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("rule-inst-home");
        let ws = temp("rule-inst-ws");
        write(&ws.join("templates/sync/opencode-rules.md"), "same");
        write(&home.join(".config/opencode/AGENTS.md"), "same");
        let fp1 = fp_for_rules(&ws, &home);
        write(&home.join(".config/opencode/AGENTS.md"), "changed");
        let fp2 = fp_for_rules(&ws, &home);
        assert_ne!(fp1, fp2);
    }

    #[test]
    fn fingerprint_changes_when_installed_rule_changes_without_mtime_or_length() {
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("rule-stale-home");
        let ws = temp("rule-stale-ws");
        let installed = home.join(".config/opencode/AGENTS.md");
        write(&ws.join("templates/sync/opencode-rules.md"), "0123456789");
        write(&installed, "0123456789");
        let fp1 = fp_for_rules(&ws, &home);
        overwrite_same_length(&installed, "abcdefghij");
        let fp2 = fp_for_rules(&ws, &home);
        assert_ne!(
            fp1, fp2,
            "preview fingerprint must detect same-length installed changes even when mtime is unchanged"
        );
    }

    fn write_opencode_config_fixture(ws: &Path, home: &Path, opencode_json: &str) {
        write(&ws.join("templates/opencode.json"), opencode_json);
        write(&ws.join("templates/tui.json"), r#"{"theme":"system"}"#);
        write(
            &ws.join("templates/playwright-mcp.config.json"),
            r#"{"browserName":"chromium"}"#,
        );
        let _ = home;
    }

    #[test]
    fn ordered_opencode_digest_sees_key_order_inside_managed_values_only() {
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("oc-ordered-home");
        let ws = temp("oc-ordered-ws");
        write_opencode_config_fixture(&ws, &home, r#"{"$schema":"x"}"#);
        let path = home.join(".config/opencode/opencode.json");
        let digests = |text: &str| {
            write(&path, text);
            let artifact = ArtifactId::OpenCodeConfig;
            (
                artifact_installed_managed_digest(&artifact, &ws, &home).unwrap(),
                artifact_installed_ordered_managed_digest(&artifact, &ws, &home)
                    .unwrap()
                    .expect("opencode.json has an ordered digest"),
            )
        };
        let base = digests(
            r#"{"provider":{"a":{},"b":{}},"permission":{"*":"ask","bash":{"*":"ask","rm *":"deny"}},"lsp":true,"agent":{"plan":{"permission":{"*":"deny","edit":"allow"}}}}"#,
        );
        // A managed key moved among the others and an unmanaged value reordered change neither.
        assert_eq!(
            digests(
                r#"{"lsp":true,"agent":{"plan":{"permission":{"*":"deny","edit":"allow"}}},"permission":{"*":"ask","bash":{"*":"ask","rm *":"deny"}},"provider":{"b":{},"a":{}}}"#,
            ),
            base
        );
        // Rules reordered inside a managed value, at its top or deeper: only the ordered digest
        // changes.
        for reordered in [
            r#"{"provider":{"a":{},"b":{}},"permission":{"bash":{"*":"ask","rm *":"deny"},"*":"ask"},"lsp":true,"agent":{"plan":{"permission":{"*":"deny","edit":"allow"}}}}"#,
            r#"{"provider":{"a":{},"b":{}},"permission":{"*":"ask","bash":{"rm *":"deny","*":"ask"}},"lsp":true,"agent":{"plan":{"permission":{"*":"deny","edit":"allow"}}}}"#,
            r#"{"provider":{"a":{},"b":{}},"permission":{"*":"ask","bash":{"*":"ask","rm *":"deny"}},"lsp":true,"agent":{"plan":{"permission":{"edit":"allow","*":"deny"}}}}"#,
        ] {
            let (sorted, ordered) = digests(reordered);
            assert_eq!(sorted, base.0);
            assert_ne!(ordered, base.1);
        }
        fs::remove_file(&path).unwrap();
        assert_eq!(
            artifact_installed_ordered_managed_digest(&ArtifactId::OpenCodeConfig, &ws, &home)
                .unwrap(),
            Some(ABSENT_DIGEST.to_string())
        );
        assert_eq!(
            artifact_installed_ordered_managed_digest(&ArtifactId::OpenCodeTui, &ws, &home)
                .unwrap(),
            None
        );
    }

    #[test]
    fn fingerprint_unchanged_by_unrelated_opencode_user_key() {
        // Holds the env lock: a test that moves XDG_CONFIG_HOME mid-way changes the digests.
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("oc-user-home");
        let ws = temp("oc-user-ws");
        write_opencode_config_fixture(
            &ws,
            &home,
            r#"{"$schema":"x","model":"m","share":"manual"}"#,
        );
        write(
            &home.join(".config/opencode/opencode.json"),
            r#"{"$schema":"x","model":"m","share":"manual","userOwned":"keep"}"#,
        );
        let surfaces = vec![SetupSurfaceId::OpenCodeConfig];
        let fp1 = setup_transaction::compute_plan_fingerprint(
            &ws,
            &surfaces,
            &setup_transaction::plan_artifacts_for_surfaces(&surfaces, &ws, &home).unwrap(),
            &home,
        )
        .unwrap();
        write(
            &home.join(".config/opencode/opencode.json"),
            r#"{"$schema":"x","model":"m","share":"manual","userOwned":"changed"}"#,
        );
        let fp2 = setup_transaction::compute_plan_fingerprint(
            &ws,
            &surfaces,
            &setup_transaction::plan_artifacts_for_surfaces(&surfaces, &ws, &home).unwrap(),
            &home,
        )
        .unwrap();
        assert_eq!(fp1, fp2);
    }

    #[test]
    fn opencode_legacy_default_record_holds_after_user_changes_unmanaged_models() {
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("oc-legacy-model-home");
        let ws = temp("oc-legacy-model-ws");
        let original = serde_json::json!({"model":"opencode-go/glm-5.2", "small_model":"opencode-go/deepseek-v4.1-flash", "lsp":true});
        let recorded = hash_json_value(&extract_managed_opencode_config(&original)).unwrap();
        let path = home.join(".config/opencode/opencode.json");
        write(
            &path,
            r#"{"model":"mine/new","small_model":"mine/small","lsp":true}"#,
        );
        assert!(opencode_record_holds(&ws, &home, &recorded));
        write(
            &path,
            r#"{"model":"mine/new","small_model":"mine/small","lsp":false}"#,
        );
        assert!(!opencode_record_holds(&ws, &home, &recorded));
    }

    #[test]
    fn fingerprint_ignores_unmanaged_opencode_model_changes() {
        let _env = crate::test_env::guard::default_xdg_config_home();
        let home = temp("oc-managed-home");
        let ws = temp("oc-managed-ws");
        write_opencode_config_fixture(&ws, &home, r#"{"$schema":"x","model":"a"}"#);
        write(
            &home.join(".config/opencode/opencode.json"),
            r#"{"$schema":"x","model":"a"}"#,
        );
        let surfaces = vec![SetupSurfaceId::OpenCodeConfig];
        let fp1 = setup_transaction::compute_plan_fingerprint(
            &ws,
            &surfaces,
            &setup_transaction::plan_artifacts_for_surfaces(&surfaces, &ws, &home).unwrap(),
            &home,
        )
        .unwrap();
        write(
            &home.join(".config/opencode/opencode.json"),
            r#"{"$schema":"x","model":"b"}"#,
        );
        let fp2 = setup_transaction::compute_plan_fingerprint(
            &ws,
            &surfaces,
            &setup_transaction::plan_artifacts_for_surfaces(&surfaces, &ws, &home).unwrap(),
            &home,
        )
        .unwrap();
        assert_eq!(fp1, fp2);
    }

    #[test]
    fn skill_digest_uses_skill_md_only() {
        let home = temp("skill-digest-home");
        let ws = temp("skill-digest-ws");
        let skill_md = crate::test_env::write_canonical_skill(&ws, None, "frontend-design", "body");
        fs::write(
            ws.join("skills/frontend-design/user-notes.md"),
            "unknown sibling",
        )
        .unwrap();
        let artifact = ArtifactId::OpenCodeSkill(SkillName::new("frontend-design").unwrap());
        let digest = artifact_source_digest(&artifact, &ws, &home).unwrap();
        assert_eq!(digest, hash_file(&skill_md).unwrap());
    }

    #[test]
    fn installed_digest_absent_when_missing() {
        let home = temp("absent-home");
        let ws = temp("absent-ws");
        write(&ws.join("templates/sync/codex-rules.md"), "rules");
        let digest =
            artifact_installed_managed_digest(&ArtifactId::CodexRules, &ws, &home).unwrap();
        assert_eq!(digest, ABSENT_DIGEST);
    }

    #[test]
    fn source_digest_errors_when_source_missing() {
        let home = temp("no-src-home");
        let ws = temp("no-src-ws");
        let err = artifact_source_digest(&ArtifactId::CodexRules, &ws, &home).unwrap_err();
        assert!(err.contains("source") || err.contains("read"));
    }
    #[test]
    fn invalid_user_config_errors_never_quote_the_file() {
        let dir = temp("parse-leak");
        let toml_path = dir.join("config.toml");
        write(
            &toml_path,
            "model = \"x\"\n[mcp_servers.gh.env]\nGITHUB_TOKEN = \"FAKE-SECRET-VALUE-123\" oops\n",
        );
        let err = artifact_installed_managed_digest_from_path(
            &ArtifactId::CodexConfig,
            &toml_path,
            &dir,
            &dir,
        )
        .unwrap_err();
        assert!(!err.contains("FAKE-SECRET"), "{err}");
        assert_eq!(err, "the Codex config.toml is not valid TOML");
        let json_path = dir.join("opencode.json");
        write(&json_path, "{\"token\": \"FAKE-SECRET-VALUE-123\" oops}");
        let err = artifact_installed_managed_digest_from_path(
            &ArtifactId::OpenCodeConfig,
            &json_path,
            &dir,
            &dir,
        )
        .unwrap_err();
        assert!(
            !err.contains("FAKE-SECRET") && !err.contains("line"),
            "{err}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_user_config_over_the_cap_is_refused_without_reading_it_whole() {
        let dir = temp("config-cap");
        let mut big = String::from("model = \"x\"\n");
        while big.len() <= MAX_USER_CONFIG_BYTES as usize {
            big.push_str("# padding padding padding padding padding padding padding padding\n");
        }
        let toml_path = dir.join("config.toml");
        write(&toml_path, &big);
        let err = artifact_installed_managed_digest_from_path(
            &ArtifactId::CodexConfig,
            &toml_path,
            &dir,
            &dir,
        )
        .unwrap_err();
        assert_eq!(err, "the Codex config.toml is larger than 1 MiB");
        let json_path = dir.join("opencode.json");
        write(
            &json_path,
            &format!("{{\"a\": \"{}\"}}", "x".repeat(big.len())),
        );
        let err = artifact_installed_managed_digest_from_path(
            &ArtifactId::OpenCodeConfig,
            &json_path,
            &dir,
            &dir,
        )
        .unwrap_err();
        assert_eq!(err, "the OpenCode opencode.json is larger than 1 MiB");
        let _ = fs::remove_dir_all(&dir);
    }
}
