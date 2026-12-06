//! End-to-end contract for the Playwright config file earlier versions installed
//! (`~/.config/playwright-mcp/config.json`): no install writes it any more, and one that is left
//! goes only while its bytes are the app's and no config names it.
//!
//! Drives the real preview, apply, rollback and uninstall paths against a temp HOME and
//! workspace; never touches the real profile.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::Value;

    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{
        apply_setup, apply_uninstall, preview_setup, preview_uninstall, rollback_setup_transaction,
        SetupResult,
    };
    use crate::managed_state::{
        artifact_identity, read_managed_state, write_managed_state_atomic, ManagedArtifactRecord,
    };
    use crate::setup_lifecycle::{OperationKind, SetupPlan, SetupSurfaceId};
    use crate::test_env::{guard, set_test_user_dirs};

    const OPENCODE: &str = "open_code_config";
    const CURSOR: &str = "cursor_mcp";
    const BOTH: [&str; 2] = [OPENCODE, CURSOR];
    /// The file as every version that installed it wrote it.
    const EARLIER_FILE: &str =
        "{\n  \"browser\": {\n    \"browserName\": \"chromium\",\n    \"isolated\": true\n  }\n}\n";
    const REMOVED_LINE: &str =
        "- ~/.config/playwright-mcp/config.json (removed: no config points to it)";

    struct Env {
        base: PathBuf,
        home: PathBuf,
        ws: PathBuf,
        playwright_config: Option<String>,
        _restore: guard::EnvRestore,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl Env {
        fn new(label: &str) -> Self {
            let lock = guard::lock();
            let restore = guard::EnvRestore::capture();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let base = std::env::temp_dir().join(format!("aw-earlier-pw-{label}-{nanos}"));
            let _ = fs::remove_dir_all(&base);
            fs::create_dir_all(base.join("home")).expect("home");
            fs::create_dir_all(base.join("workspace")).expect("workspace");
            set_test_user_dirs(&base.join("home"));
            let ws = base.join("workspace").canonicalize().expect("workspace");
            // The file is looked for in the temp HOME, never at a path set for the real one.
            let playwright_config = std::env::var("PLAYWRIGHT_MCP_CONFIG_PATH").ok();
            unsafe {
                std::env::set_var("RIGGVERK_WORKSPACE_PATH", &ws);
                std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
                std::env::remove_var("CODEX_HOME");
                std::env::remove_var("PLAYWRIGHT_MCP_CONFIG_PATH");
            }
            let home = crate::platform_paths::resolve_user_home(
                &crate::platform_paths::PlatformEnv::from_process_env(),
                crate::platform_paths::Platform::current(),
            )
            .expect("resolved home");
            Self {
                base,
                home,
                ws,
                playwright_config,
                _restore: restore,
                _lock: lock,
            }
        }

        fn file(&self) -> PathBuf {
            ArtifactId::OpenCodePlaywrightMcp
                .resolve_dest(&self.home, &self.ws)
                .expect("path of the earlier file")
        }

        fn opencode(&self) -> PathBuf {
            self.home.join(".config/opencode/opencode.json")
        }

        fn cursor(&self) -> PathBuf {
            self.home.join(".cursor/mcp.json")
        }

        fn codex(&self) -> PathBuf {
            self.home.join(".codex/config.toml")
        }

        fn preview(&self, surfaces: &[&str]) -> SetupPlan {
            preview_setup(surfaces.iter().map(|s| s.to_string()).collect()).expect("preview")
        }

        fn apply(&self, surfaces: &[&str]) -> SetupResult {
            let plan = self.preview(surfaces);
            let result = apply_setup(
                surfaces.iter().map(|s| s.to_string()).collect(),
                true,
                plan.plan_fingerprint,
                plan.preview_token,
            )
            .expect("apply");
            assert!(result.success, "apply: {}", result.message);
            self.assert_a_file_that_is_gone_is_named_nowhere();
            result
        }

        /// The invariant of every removal: where the file is gone, no config the app knows
        /// names it.
        fn assert_a_file_that_is_gone_is_named_nowhere(&self) {
            if !self.file().exists() {
                assert!(
                    !crate::earlier_playwright_config::still_named(
                        &self.home,
                        &self.ws,
                        &self.file(),
                        &[]
                    ),
                    "the file is gone while a config names it"
                );
            }
        }

        /// Whether a string of the JSON config holds the file's path. Read from the parsed
        /// strings, so a Windows path is compared without its JSON escapes.
        fn names_the_file(&self, config: &Path) -> bool {
            fn holds(value: &Value, file: &str) -> bool {
                match value {
                    Value::String(text) => text.contains(file),
                    Value::Array(items) => items.iter().any(|item| holds(item, file)),
                    Value::Object(map) => map.values().any(|item| holds(item, file)),
                    _ => false,
                }
            }
            let value: Value = serde_json::from_str(&fs::read_to_string(config).expect("config"))
                .expect("a JSON config");
            holds(&value, self.file().to_string_lossy().as_ref())
        }

        /// The state 2026.12.1 left after an install of both surfaces: each Playwright entry
        /// with `--config <file>` after the package, the file itself, and the records of the
        /// three as that version wrote them (the entries by their digests, the file by its
        /// hash). Built from an install of this version, so every other value is current.
        fn as_the_earlier_version_installed(&self) {
            self.apply(&BOTH);
            assert!(!self.file().exists());
            let file = self.file();
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, EARLIER_FILE).unwrap();
            let mut state = read_managed_state(&self.ws).expect("managed state");
            for (artifact, path, words, owned_path) in [
                (
                    ArtifactId::OpenCodeConfig,
                    self.opencode(),
                    ["mcp", "playwright", "command"],
                    "mcp.playwright",
                ),
                (
                    ArtifactId::CursorMcp,
                    self.cursor(),
                    ["mcpServers", "playwright", "args"],
                    "mcpServers.playwright",
                ),
            ] {
                let mut config: Value =
                    serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
                let identity = artifact_identity(&artifact);
                let record = state
                    .artifacts
                    .iter_mut()
                    .find(|record| record.identity == identity)
                    .expect("the install recorded the file");
                // The record names the entry by a digest: of its value in `opencode.json`, and
                // the one the planner compares for an MCP file.
                let digest_of = |entry: &Value| {
                    if artifact == ArtifactId::OpenCodeConfig {
                        crate::claude_settings::value_digest(entry)
                    } else {
                        crate::setup_fingerprint::artifact_installed_managed_digest(
                            &artifact, &self.ws, &self.home,
                        )
                        .expect("digest of the installed entry")
                    }
                };
                let entry = &mut config[words[0]][words[1]];
                assert_eq!(
                    record.owned_values.as_ref().unwrap()[owned_path],
                    digest_of(entry),
                    "{owned_path}"
                );
                let command = entry[words[2]].as_array_mut().expect("the command words");
                let package = command
                    .iter()
                    .position(|word| {
                        word.as_str()
                            .is_some_and(|word| word.starts_with("@playwright/mcp@"))
                    })
                    .expect("the package word");
                command.splice(
                    package + 1..package + 1,
                    [
                        Value::from("--config"),
                        Value::from(file.to_string_lossy().into_owned()),
                    ],
                );
                fs::write(&path, serde_json::to_string_pretty(&config).unwrap() + "\n").unwrap();
                let digest = digest_of(&config[words[0]][words[1]]);
                record
                    .owned_values
                    .as_mut()
                    .unwrap()
                    .insert(owned_path.to_string(), digest);
                record.hash = crate::setup_fingerprint::artifact_installed_managed_digest(
                    &artifact, &self.ws, &self.home,
                )
                .expect("digest of the installed file");
            }
            state.artifacts.push(ManagedArtifactRecord {
                identity: artifact_identity(&ArtifactId::OpenCodePlaywrightMcp),
                hash: crate::setup_fingerprint::artifact_installed_managed_digest(
                    &ArtifactId::OpenCodePlaywrightMcp,
                    &self.ws,
                    &self.home,
                )
                .expect("digest of the file"),
                surface: Some(OPENCODE.to_string()),
                role_models: Default::default(),
                replaced: Default::default(),
                origin_unknown: Default::default(),
                after_removal: false,
                owned_values: None,
            });
            state.artifacts.sort_by(|a, b| a.identity.cmp(&b.identity));
            write_managed_state_atomic(&self.ws, &state).expect("managed state");
            assert!(self.names_the_file(&self.opencode()));
            assert!(self.names_the_file(&self.cursor()));
        }

        /// The status and the OpenCode health say what the plan says: nothing to do, no warning.
        fn assert_status_and_health_ask_for_nothing(&self) {
            let status = crate::commands::setup::get_installation_status(
                BOTH.iter().map(|s| s.to_string()).collect(),
            )
            .expect("status");
            assert_eq!(
                status.state,
                crate::installation_status::InstallationState::Current,
                "{}",
                status.summary
            );
            let health = crate::commands::compute_opencode_health(
                &self.home,
                Some(&self.ws),
                None,
                [true; 3],
            );
            assert_eq!(health.config_status, "synced");
            assert!(health.config_diverged_keys.is_empty());
            assert!(health.warnings.is_empty(), "{:?}", health.warnings);
        }

        fn has_a_record_of_the_file(&self) -> bool {
            let identity = artifact_identity(&ArtifactId::OpenCodePlaywrightMcp);
            read_managed_state(&self.ws)
                .is_some_and(|state| state.artifacts.iter().any(|r| r.identity == identity))
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            if let Some(path) = &self.playwright_config {
                unsafe { std::env::set_var("PLAYWRIGHT_MCP_CONFIG_PATH", path) };
            }
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn details(plan: &SetupPlan, surface: SetupSurfaceId) -> Vec<String> {
        plan.operations
            .iter()
            .filter(|op| op.surface == surface)
            .flat_map(|op| op.details.clone())
            .collect()
    }

    fn set_opencode_target(on: bool) {
        const TARGET: &str = "opencode_config";
        let mut settings = crate::settings::load();
        settings
            .enabled_target_ids
            .retain(|enabled| enabled != TARGET);
        if on {
            settings.enabled_target_ids.push(TARGET.to_string());
        }
        settings.enabled_target_ids =
            crate::agent_targets::normalize_enabled_ids(&settings.enabled_target_ids);
        crate::settings::save_with_revision_check(settings, None).expect("settings");
    }

    #[test]
    fn a_fresh_install_writes_no_such_file_and_no_entry_names_one() {
        let env = Env::new("fresh");
        env.apply(&BOTH);
        assert!(!env.file().exists());
        assert!(!env.file().parent().unwrap().exists());
        for config in [env.opencode(), env.cursor()] {
            let text = fs::read_to_string(config).unwrap();
            assert!(!text.contains("--config"), "{text}");
            assert!(!text.contains("playwright-mcp/config.json"), "{text}");
            assert!(text.contains("--no-webmcp"));
        }
        assert!(!env.has_a_record_of_the_file());
        assert!(!env.preview(&BOTH).has_pending_changes);
        env.assert_status_and_health_ask_for_nothing();
    }

    #[test]
    fn an_earlier_install_loses_the_pair_and_the_file_in_one_update_and_undo_puts_all_back() {
        let env = Env::new("upgrade");
        env.as_the_earlier_version_installed();
        let before = [env.file(), env.opencode(), env.cursor()].map(|p| fs::read(p).unwrap());

        let plan = env.preview(&BOTH);
        assert!(!plan.is_blocked, "{:?}", plan.conflicts);
        assert_eq!(
            details(&plan, SetupSurfaceId::OpenCodeConfig),
            ["~ opencode.json mcp.playwright (updated)", REMOVED_LINE]
        );
        assert_eq!(
            details(&plan, SetupSurfaceId::CursorMcp),
            ["~ mcp.json mcpServers.playwright (updated)"]
        );

        let result = env.apply(&BOTH);
        assert!(!env.file().exists());
        // Its folder is not the app's to remove: it stays, empty.
        assert!(env.file().parent().unwrap().is_dir());
        assert!(!env.names_the_file(&env.opencode()));
        assert!(!env.names_the_file(&env.cursor()));
        assert!(!env.has_a_record_of_the_file());
        assert!(!env.preview(&BOTH).has_pending_changes);

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "{}", rolled.message);
        let after = [env.file(), env.opencode(), env.cursor()].map(|p| fs::read(p).unwrap());
        assert_eq!(
            after, before,
            "the file and both entries are back, byte for byte"
        );
        // And the same Update is offered again, with nothing in the way.
        let again = env.preview(&BOTH);
        assert!(!again.is_blocked, "{:?}", again.conflicts);
        assert!(details(&again, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string()));
    }

    #[test]
    fn the_file_stays_while_an_entry_this_plan_does_not_write_names_it() {
        let env = Env::new("page-by-page");
        env.as_the_earlier_version_installed();
        // The OpenCode page alone: Cursor's entry still passes the file.
        let alone = env.preview(&[OPENCODE]);
        assert!(
            !details(&alone, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string())
        );
        env.apply(&[OPENCODE]);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
        assert!(!env.names_the_file(&env.opencode()));
        assert!(env.names_the_file(&env.cursor()));
        assert!(!env.preview(&[OPENCODE]).has_pending_changes);

        // Cursor's page alone does not plan the OpenCode config, whose file it is.
        env.apply(&[CURSOR]);
        assert!(env.file().exists());
        assert!(!env.names_the_file(&env.cursor()));

        // Nothing names it now: the next plan of the OpenCode config removes it.
        let plan = env.preview(&BOTH);
        assert_eq!(
            details(&plan, SetupSurfaceId::OpenCodeConfig),
            [REMOVED_LINE]
        );
        assert_eq!(
            plan.operations
                .iter()
                .map(|op| (op.surface, op.kind))
                .collect::<Vec<_>>(),
            [(SetupSurfaceId::OpenCodeConfig, OperationKind::Remove)]
        );
        // An apply takes the surfaces that have something to do.
        let result = env.apply(&[OPENCODE]);
        assert!(!env.file().exists());
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
    }

    #[test]
    fn a_config_that_names_the_file_after_the_preview_refuses_the_apply() {
        let env = Env::new("named-after-preview");
        env.as_the_earlier_version_installed();
        let plan = env.preview(&BOTH);
        assert!(details(&plan, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string()));
        fs::create_dir_all(env.codex().parent().unwrap()).unwrap();
        fs::write(
            env.codex(),
            format!(
                "[mcp_servers.playwright]\nargs = [\"--config\", \"{}\"]\n",
                env.file().display()
            ),
        )
        .unwrap();
        let refused = apply_setup(
            BOTH.iter().map(|s| s.to_string()).collect(),
            true,
            plan.plan_fingerprint,
            plan.preview_token,
        );
        let error = refused.expect_err("the reviewed plan no longer holds");
        assert!(error.contains("fingerprint"), "{error}");
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
    }

    #[test]
    fn a_codex_entry_the_user_pasted_keeps_the_file_until_it_is_gone() {
        let env = Env::new("codex-snippet");
        env.as_the_earlier_version_installed();
        fs::create_dir_all(env.codex().parent().unwrap()).unwrap();
        let snippet = format!(
            "[mcp_servers.playwright]\ncommand = \"npx\"\nargs = [\"@playwright/mcp\", \"--config\", \"{}\"]\n",
            env.file().display()
        );
        fs::write(env.codex(), &snippet).unwrap();

        let plan = env.preview(&BOTH);
        assert!(!details(&plan, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string()));
        env.apply(&BOTH);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
        assert!(!env.names_the_file(&env.opencode()));
        assert!(!env.names_the_file(&env.cursor()));
        assert_eq!(fs::read_to_string(env.codex()).unwrap(), snippet);
        // No conflict and nothing pending: the file waits without a word.
        let waiting = env.preview(&BOTH);
        assert!(!waiting.has_pending_changes && waiting.conflicts.is_empty());

        fs::write(env.codex(), "model = \"x\"\n").unwrap();
        assert_eq!(
            details(&env.preview(&BOTH), SetupSurfaceId::OpenCodeConfig),
            [REMOVED_LINE]
        );
        env.apply(&[OPENCODE]);
        assert!(!env.file().exists());
    }

    #[test]
    fn a_cursor_entry_the_user_changed_that_still_passes_the_file_keeps_it() {
        let env = Env::new("cursor-changed");
        env.as_the_earlier_version_installed();
        let mut config: Value =
            serde_json::from_str(&fs::read_to_string(env.cursor()).unwrap()).unwrap();
        config["mcpServers"]["playwright"]["args"]
            .as_array_mut()
            .unwrap()
            .push(Value::from("--headless"));
        let changed = serde_json::to_string_pretty(&config).unwrap() + "\n";
        fs::write(env.cursor(), &changed).unwrap();

        let plan = env.preview(&BOTH);
        assert!(plan
            .conflicts
            .iter()
            .any(|op| op.surface == SetupSurfaceId::CursorMcp));
        assert!(!details(&plan, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string()));
        // The OpenCode config is not held up by Cursor's conflict.
        env.apply(&[OPENCODE]);
        assert!(!env.names_the_file(&env.opencode()));
        assert_eq!(fs::read_to_string(env.cursor()).unwrap(), changed);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
    }

    #[test]
    fn an_opencode_entry_the_user_changed_that_still_passes_the_file_keeps_it() {
        let env = Env::new("opencode-changed");
        env.as_the_earlier_version_installed();
        let mut config: Value =
            serde_json::from_str(&fs::read_to_string(env.opencode()).unwrap()).unwrap();
        config["mcp"]["playwright"]["command"]
            .as_array_mut()
            .unwrap()
            .push(Value::from("--headless"));
        let changed = serde_json::to_string_pretty(&config).unwrap() + "\n";
        fs::write(env.opencode(), &changed).unwrap();

        let plan = env.preview(&BOTH);
        assert!(plan
            .conflicts
            .iter()
            .any(|op| op.surface == SetupSurfaceId::OpenCodeConfig));
        // Cursor's entry is written; the file stays for the entry the conflict leaves.
        env.apply(&[CURSOR]);
        assert!(!env.names_the_file(&env.cursor()));
        assert_eq!(fs::read_to_string(env.opencode()).unwrap(), changed);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
    }

    #[test]
    fn a_light_harness_entry_of_the_users_that_passes_the_file_keeps_it() {
        let env = Env::new("light-file");
        env.as_the_earlier_version_installed();
        let light = crate::light_harness::light_harnesses()
            .iter()
            .filter_map(|harness| crate::light_harness::LightHarnessId::new(harness.id))
            .find(|id| id.mcp().is_some())
            .expect("a light harness with an MCP file");
        let theirs = ArtifactId::HarnessMcp(light)
            .resolve_dest(&env.home, &env.ws)
            .expect("its MCP file");
        fs::create_dir_all(theirs.parent().unwrap()).unwrap();
        fs::write(
            &theirs,
            "{\"mcpServers\": {\"mine\": {\"args\": [\"--config\", \"~/.config/playwright-mcp/config.json\"]}}}\n",
        )
        .unwrap();
        env.apply(&BOTH);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
        assert!(!env.preview(&BOTH).has_pending_changes);
    }

    #[test]
    fn a_file_the_user_changed_is_theirs_and_is_no_conflict() {
        let env = Env::new("changed-file");
        env.as_the_earlier_version_installed();
        let theirs = "{\n  \"browser\": {\n    \"browserName\": \"firefox\"\n  }\n}\n";
        fs::write(env.file(), theirs).unwrap();

        let plan = env.preview(&BOTH);
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        assert!(!details(&plan, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string()));
        env.apply(&BOTH);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), theirs);
        let after = env.preview(&BOTH);
        assert!(!after.has_pending_changes && after.conflicts.is_empty());
        assert!(after.manual_steps.is_empty(), "{:?}", after.manual_steps);
        env.assert_status_and_health_ask_for_nothing();
    }

    #[test]
    fn the_bytes_every_version_shipped_prove_the_file_without_a_record() {
        let env = Env::new("no-record");
        env.as_the_earlier_version_installed();
        let identity = artifact_identity(&ArtifactId::OpenCodePlaywrightMcp);
        let mut state = read_managed_state(&env.ws).expect("managed state");
        state.artifacts.retain(|record| record.identity != identity);
        write_managed_state_atomic(&env.ws, &state).expect("managed state");

        let plan = env.preview(&BOTH);
        assert!(details(&plan, SetupSurfaceId::OpenCodeConfig).contains(&REMOVED_LINE.to_string()));
        env.apply(&BOTH);
        assert!(!env.file().exists());
    }

    #[test]
    fn an_uninstall_removes_the_file_that_nothing_names_and_its_undo_puts_it_back() {
        let env = Env::new("uninstall-clean");
        env.as_the_earlier_version_installed();
        // Page by page, so the entries are current and the file is still there.
        env.apply(&[OPENCODE]);
        env.apply(&[CURSOR]);
        assert!(env.file().exists());

        let view = preview_uninstall().expect("uninstall preview");
        let listed = serde_json::to_string(&view.removable).unwrap();
        assert!(listed.contains("playwright-mcp"), "{listed}");
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert!(!env.file().exists());
        env.assert_a_file_that_is_gone_is_named_nowhere();

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
    }

    #[test]
    fn an_uninstall_before_the_first_update_leaves_the_file_its_entries_still_name() {
        let env = Env::new("uninstall-named");
        env.as_the_earlier_version_installed();
        let view = preview_uninstall().expect("uninstall preview");
        let removable = serde_json::to_string(&view.removable).unwrap();
        assert!(!removable.contains("playwright-mcp"), "{removable}");
        let preserved = serde_json::to_string(&view.preserved).unwrap();
        assert!(preserved.contains("playwright-mcp"), "{preserved}");
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
    }

    #[test]
    fn with_the_opencode_target_off_the_file_stays_and_nothing_is_pending_for_it() {
        let env = Env::new("target-off");
        env.as_the_earlier_version_installed();
        set_opencode_target(false);
        // The removal takes the app's entry out of opencode.json; it rewrites none, so the file
        // the installed entry names stays in this Update.
        env.apply(&BOTH);
        assert_eq!(fs::read_to_string(env.file()).unwrap(), EARLIER_FILE);
        let after = env.preview(&BOTH);
        assert!(!after.has_pending_changes, "{:?}", after.operations);
        assert!(after.conflicts.is_empty(), "{:?}", after.conflicts);
    }
}
