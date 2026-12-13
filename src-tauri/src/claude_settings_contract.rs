//! End-to-end contract for the attribution values of Claude Code's `settings.json`.
//!
//! Drives the real preview, apply, rollback and uninstall paths against a temp HOME and
//! workspace; never touches the real profile.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::{Map, Value};

    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{
        apply_setup, apply_uninstall, preview_setup, preview_uninstall, rollback_setup_transaction,
        SetupResult,
    };
    use crate::managed_state::{artifact_identity, read_managed_state};
    use crate::setup_lifecycle::{OperationKind, SetupSurfaceId};
    use crate::setup_transaction::{self, PreviousState, RollbackAction};
    use crate::test_env::{guard, set_test_user_dirs};

    const SURFACE: &str = "claude_config";
    /// What a user keeps in settings.json, in an order worth keeping.
    const USER_FILE: &str = "{\n  \"env\": {\n    \"FOO\": \"1\"\n  },\n  \"permissions\": {\n    \"allow\": [\n      \"Bash(ls)\"\n    ]\n  },\n  \"hooks\": {\n    \"PreToolUse\": []\n  },\n  \"model\": \"opus\"\n}\n";

    struct Env {
        base: PathBuf,
        home: PathBuf,
        ws: PathBuf,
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
            let base = std::env::temp_dir().join(format!("aw-claude-settings-{label}-{nanos}"));
            let _ = fs::remove_dir_all(&base);
            fs::create_dir_all(base.join("home")).expect("home");
            fs::create_dir_all(base.join("workspace")).expect("workspace");
            set_test_user_dirs(&base.join("home"));
            let ws = base.join("workspace").canonicalize().expect("workspace");
            unsafe {
                std::env::set_var("RIGGVERK_WORKSPACE_PATH", &ws);
                std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
            }
            let home = crate::platform_paths::resolve_user_home(
                &crate::platform_paths::PlatformEnv::from_process_env(),
                crate::platform_paths::Platform::current(),
            )
            .expect("resolved home");
            // The target is off by default; these tests are about it being on.
            let mut settings = crate::settings::load();
            settings.enabled_target_ids.push(SURFACE.to_string());
            settings.enabled_target_ids =
                crate::agent_targets::normalize_enabled_ids(&settings.enabled_target_ids);
            crate::settings::save_with_revision_check(settings, None).expect("settings");
            Self {
                base,
                home,
                ws,
                _restore: restore,
                _lock: lock,
            }
        }

        fn settings(&self) -> PathBuf {
            self.home.join(".claude/settings.json")
        }

        fn write_settings(&self, text: &str) {
            fs::create_dir_all(self.settings().parent().unwrap()).unwrap();
            fs::write(self.settings(), text).unwrap();
        }

        fn read_settings(&self) -> String {
            fs::read_to_string(self.settings()).expect("settings.json")
        }

        fn planned(&self) -> setup_transaction::PlannedArtifact {
            setup_transaction::plan_artifacts_for_surfaces(
                &[SetupSurfaceId::ClaudeConfig],
                &self.ws,
                &self.home,
            )
            .expect("plan")
            .into_iter()
            .find(|planned| planned.artifact == ArtifactId::ClaudeSettings)
            .expect("settings.json planned")
        }

        fn apply(&self) -> SetupResult {
            self.apply_surfaces(&[SURFACE])
        }

        fn apply_surfaces(&self, surfaces: &[&str]) -> SetupResult {
            let surfaces: Vec<String> = surfaces.iter().map(|s| s.to_string()).collect();
            let plan = preview_setup(surfaces.clone()).expect("preview");
            let result = apply_setup(surfaces, false, plan.plan_fingerprint, plan.preview_token)
                .expect("apply");
            assert!(result.success, "apply: {}", result.message);
            result
        }

        /// Applies the Claude rules file alone: the managed state is written, and settings.json,
        /// which the review shows as nothing to apply, stays out of it.
        fn apply_rules(&self) -> SetupResult {
            self.apply_surfaces(&["claude_rules"])
        }

        /// The surface has nothing to apply: no pending change, no fingerprint to apply with.
        fn assert_nothing_to_apply(&self) {
            let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
            assert!(!plan.has_pending_changes);
            assert!(plan.plan_fingerprint.is_none());
            assert!(apply_setup(
                vec![SURFACE.to_string()],
                false,
                plan.plan_fingerprint,
                plan.preview_token
            )
            .is_err());
        }

        fn record(&self) -> Option<String> {
            let identity = artifact_identity(&ArtifactId::ClaudeSettings);
            read_managed_state(&self.ws)?
                .artifacts
                .into_iter()
                .find(|record| record.identity == identity)
                .map(|record| record.hash)
        }

        fn source_digest(&self) -> String {
            crate::setup_fingerprint::artifact_source_digest(
                &ArtifactId::ClaudeSettings,
                &crate::setup_roots::bundled_root().unwrap(),
                &self.home,
            )
            .expect("source digest")
        }

        /// The review lines of the settings.json operation.
        fn details(&self) -> Vec<String> {
            preview_setup(vec![SURFACE.to_string()])
                .expect("preview")
                .operations
                .into_iter()
                .find(|op| op.surface == SetupSurfaceId::ClaudeConfig)
                .map(|op| op.details)
                .unwrap_or_default()
        }

        fn plan_text(&self) -> String {
            serde_json::to_string(&preview_setup(vec![SURFACE.to_string()]).expect("preview"))
                .unwrap()
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn parse(text: &str) -> Map<String, Value> {
        match serde_json::from_str(text).expect("json") {
            Value::Object(map) => map,
            _ => panic!("not an object"),
        }
    }

    fn keys(config: &Map<String, Value>) -> Vec<&str> {
        config.keys().map(String::as_str).collect()
    }

    /// The review of an Update that adds the two attribution values to an existing file.
    const ATTRIBUTION_ADDED: [&str; 2] = [
        "~ settings.json attribution.commit (added)",
        "~ settings.json attribution.pr (added)",
    ];

    fn hidden() -> Value {
        serde_json::json!({"commit": "", "pr": ""})
    }

    #[test]
    fn a_missing_file_is_created_with_the_two_values_only() {
        let env = Env::new("create");
        let planned = env.planned();
        assert_eq!(planned.kind, OperationKind::Create);
        assert_eq!(planned.previous_state, PreviousState::Absent);
        assert_eq!(planned.rollback_action, RollbackAction::RemoveCreatedFile);
        assert_eq!(
            env.details(),
            [
                "+ ~/.claude/settings.json (new file)",
                "~ settings.json attribution.commit (added)",
                "~ settings.json attribution.pr (added)"
            ]
        );

        let result = env.apply();
        assert_eq!(
            env.read_settings(),
            "{\n  \"attribution\": {\n    \"commit\": \"\",\n    \"pr\": \"\"\n  }\n}\n"
        );
        assert_eq!(env.record(), Some(env.source_digest()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(env.settings()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600, "a new file is owner-only");
        }
        // Owned and hidden: nothing left to do.
        assert_eq!(env.planned().kind, OperationKind::NoChange);

        // Undo removes the file the apply created.
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert!(!env.settings().exists());
        assert_eq!(env.record(), None);
    }

    #[test]
    fn the_users_keys_and_their_order_survive_install_and_undo_restores_the_exact_bytes() {
        let env = Env::new("preserve");
        env.write_settings(USER_FILE);

        let planned = env.planned();
        assert_eq!(planned.kind, OperationKind::Update);
        assert_eq!(planned.previous_state, PreviousState::MergeableConfigFile);
        assert_eq!(
            planned.rollback_action,
            RollbackAction::RestoreManagedConfigFile
        );
        assert_eq!(env.details(), ATTRIBUTION_ADDED);
        let result = env.apply();

        let installed = parse(&env.read_settings());
        let before = parse(USER_FILE);
        for (key, value) in &before {
            assert_eq!(installed.get(key), Some(value), "{key} kept");
        }
        assert_eq!(
            keys(&installed),
            ["env", "permissions", "hooks", "model", "attribution"]
        );
        assert_eq!(installed.get("attribution"), Some(&hidden()));
        assert_eq!(env.record(), Some(env.source_digest()));

        // The backup holds the whole file as it was.
        let backup = env
            .base
            .join("backups/setup")
            .join(&result.transaction_id)
            .join("artifacts/claude-settings");
        assert_eq!(fs::read_to_string(backup).expect("backup"), USER_FILE);

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(env.read_settings(), USER_FILE);
    }

    #[test]
    fn an_edit_after_install_survives_undo_and_only_the_two_values_go() {
        let env = Env::new("undo-later");
        env.write_settings(USER_FILE);
        let result = env.apply();

        let mut edited = parse(&env.read_settings());
        edited.insert("model".into(), Value::String("sonnet".into()));
        edited.insert("theme".into(), Value::String("dark".into()));
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(edited)).unwrap());

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(
            keys(&restored),
            ["env", "permissions", "hooks", "model", "theme"],
            "the attribution object the apply created is gone"
        );
        assert_eq!(restored.get("model"), Some(&Value::String("sonnet".into())));
    }

    #[test]
    fn an_attribution_object_the_user_had_keeps_its_other_keys_through_install_and_undo() {
        let env = Env::new("object");
        let before =
            "{\n  \"attribution\": {\n    \"sessionUrl\": true\n  },\n  \"model\": \"x\"\n}\n";
        env.write_settings(before);
        assert_eq!(env.planned().kind, OperationKind::Update);
        let result = env.apply();
        let installed = parse(&env.read_settings());
        assert_eq!(
            installed.get("attribution"),
            Some(&serde_json::json!({"sessionUrl": true, "commit": "", "pr": ""}))
        );
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(env.read_settings(), before);
    }

    #[test]
    fn attribution_the_user_set_is_left_as_it_is_and_never_recorded() {
        let env = Env::new("user-set");
        // The managed state exists (the rules file is new), so a missing record means something.
        env.apply_rules();
        assert!(read_managed_state(&env.ws).is_some());
        for text in [
            // custom text
            "{\"attribution\":{\"commit\":\"Co-authored by me\",\"pr\":\"\"}}\n",
            "{\"attribution\":{\"commit\":\"\",\"pr\":\"Mine\"}}\n",
            // only one key
            "{\"attribution\":{\"commit\":\"\"}}\n",
            "{\"attribution\":{\"pr\":\"\"}}\n",
            // the older switches
            "{\"attribution\":false}\n",
            "{\"includeCoAuthoredBy\":false}\n",
            "{\"includeCoAuthoredBy\":false,\"attribution\":{}}\n",
        ] {
            env.write_settings(text);
            assert_eq!(env.planned().kind, OperationKind::Manual, "{text}");
            let status = crate::installation_status::status_for_surfaces(
                &[SetupSurfaceId::ClaudeConfig],
                &env.ws,
                &env.home,
            )
            .expect("status");
            assert_eq!(
                status.surfaces[0].detail, "you set attribution yourself; Riggverk leaves it as is",
                "{text}"
            );
            env.assert_nothing_to_apply();
            assert_eq!(env.read_settings(), text, "never rewritten");
            assert_eq!(env.record(), None, "{text}");
        }
    }

    #[test]
    fn hidden_attribution_without_a_record_is_the_users_own_and_is_not_adopted() {
        let env = Env::new("own-empty");
        let text = "{\"attribution\":{\"commit\":\"\",\"pr\":\"\"},\"model\":\"x\"}\n";
        env.write_settings(text);
        assert_eq!(env.planned().kind, OperationKind::Manual);
        // The managed state is written (the rules file is new), and still holds no record for it.
        env.apply_rules();
        assert!(read_managed_state(&env.ws).is_some());
        assert_eq!(env.record(), None);
        assert_eq!(env.planned().kind, OperationKind::Manual);
        assert_eq!(env.read_settings(), text);

        // Nor is it listed as something Riggverk merged into when the app is uninstalled.
        let plan = preview_uninstall().expect("uninstall preview");
        let path = env.settings().display().to_string();
        assert!(plan.merged.iter().all(|item| item.path != path), "{path}");
        assert!(plan.removable.iter().all(|item| item.path != path));
    }

    #[test]
    fn hidden_attribution_the_app_wrote_is_current_and_comes_back_when_removed() {
        let env = Env::new("owned");
        env.write_settings(USER_FILE);
        env.apply();
        assert_eq!(env.planned().kind, OperationKind::NoChange);
        let status = crate::installation_status::status_for_surfaces(
            &[SetupSurfaceId::ClaudeConfig],
            &env.ws,
            &env.home,
        )
        .expect("status");
        assert_eq!(
            status.surfaces[0].detail,
            "attribution hidden by Riggverk · a project's .claude/settings.json or managed settings can override it"
        );

        // The user takes the keys out again: the target is still on, so they are written back.
        let mut config = parse(&env.read_settings());
        config.shift_remove("attribution");
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        assert_eq!(env.planned().kind, OperationKind::Update);
        env.apply();
        assert_eq!(
            parse(&env.read_settings()).get("attribution"),
            Some(&hidden())
        );

        // Custom text over the app's value is the user's choice from then on.
        let mut config = parse(&env.read_settings());
        config.insert(
            "attribution".into(),
            serde_json::json!({"commit": "mine", "pr": ""}),
        );
        let custom = serde_json::to_string_pretty(&Value::Object(config)).unwrap();
        env.write_settings(&custom);
        assert_eq!(env.planned().kind, OperationKind::Manual);
        env.assert_nothing_to_apply();
        assert_eq!(env.read_settings(), custom);
    }

    #[test]
    fn a_file_the_app_does_not_edit_is_a_conflict_that_is_never_written_or_shown() {
        let env = Env::new("strict");
        env.apply_rules();
        for (text, reason) in [
            (
                "{\n  // SECRET-MARKER\n  \"model\": \"x\"\n}\n".to_string(),
                "the file has comments",
            ),
            (
                "{\"model\": \"SECRET-MARKER\",}\n".to_string(),
                "the file has a trailing comma",
            ),
            (
                "{\"model\": SECRET-MARKER}\n".to_string(),
                "the file is not valid JSON",
            ),
            (
                "[\"SECRET-MARKER\"]\n".to_string(),
                "the top level of the file is not an object",
            ),
            (
                "\u{feff}{\"model\": \"SECRET-MARKER\"}\n".to_string(),
                "the file starts with a byte order mark",
            ),
            (
                format!(
                    "{{\"model\": \"SECRET-MARKER\", \"pad\": \"{}\"}}",
                    "x".repeat(1_100_000)
                ),
                "the file is larger than 1 MiB",
            ),
            (
                "{\"attribution\": \"SECRET-MARKER\"}\n".to_string(),
                "attribution has an unexpected type",
            ),
            (
                "{\"attribution\": null}\n".to_string(),
                "attribution has an unexpected type",
            ),
        ] {
            env.write_settings(&text);
            assert_eq!(env.planned().kind, OperationKind::Conflict, "{reason}");
            let review = env.plan_text();
            assert!(review.contains(reason), "{reason}: {review}");
            assert!(!review.contains("SECRET-MARKER"), "{review}");
            let status = crate::installation_status::status_for_surfaces(
                &[SetupSurfaceId::ClaudeConfig],
                &env.ws,
                &env.home,
            )
            .expect("status");
            let shown = serde_json::to_string(&status).unwrap();
            assert!(shown.contains(reason), "{reason}: {shown}");
            assert!(!shown.contains("SECRET-MARKER"), "{shown}");
            env.assert_nothing_to_apply();
            assert_eq!(env.read_settings(), text, "never rewritten");
            assert_eq!(env.record(), None);
        }
        // Not a regular file: a folder in the place of the file.
        fs::remove_file(env.settings()).unwrap();
        fs::create_dir_all(env.settings()).unwrap();
        assert_eq!(env.planned().kind, OperationKind::Conflict);
    }

    #[test]
    fn a_moved_config_folder_is_a_conflict_and_nothing_is_written() {
        let env = Env::new("config-dir");
        let _moved = crate::claude_settings::test_override::set();
        assert_eq!(env.planned().kind, OperationKind::Conflict);
        let review = env.plan_text();
        assert!(
            review
                .contains("CLAUDE_CONFIG_DIR is set; Riggverk only edits ~/.claude/settings.json"),
            "{review}"
        );
        env.assert_nothing_to_apply();
        assert!(!env.settings().exists());
        assert_eq!(env.record(), None);
    }

    #[test]
    fn a_symlinked_file_is_a_conflict_and_is_not_followed() {
        #[cfg(unix)]
        {
            let env = Env::new("symlink");
            let target = env.base.join("elsewhere.json");
            fs::write(&target, "{}\n").unwrap();
            fs::create_dir_all(env.settings().parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&target, env.settings()).unwrap();
            assert_eq!(env.planned().kind, OperationKind::Conflict);
            env.assert_nothing_to_apply();
            assert_eq!(fs::read_to_string(&target).unwrap(), "{}\n");
        }
    }

    #[test]
    fn uninstall_removes_the_attribution_leaves_and_the_overrides_and_keeps_the_users_keys() {
        let env = Env::new("uninstall");
        env.write_settings(USER_FILE);
        env.set_target(OVERRIDES_TARGET, true);
        // The rules file is removable, so the uninstall has something to remove.
        env.apply_surfaces(&[SURFACE, "claude_rules"]);
        assert_eq!(overrides_of(&env.read_settings()).len(), ON_REQUEST.len());

        let plan = preview_uninstall().expect("uninstall preview");
        let path = env.settings().display().to_string();
        let shown = serde_json::to_value(&plan).unwrap();
        assert!(
            shown["edited"]
                .as_array()
                .is_some_and(|items| items.iter().any(|item| item["path"] == path.as_str())),
            "{shown}"
        );
        assert!(plan.removable.iter().all(|item| item.path != path));
        assert!(
            plan.merged.iter().all(|item| item.path != path),
            "an edited file is not also listed as left in place"
        );
        let result = apply_uninstall(plan.plan_fingerprint, plan.preview_token).expect("uninstall");
        assert!(result.success, "uninstall: {}", result.message);
        assert_eq!(
            env.read_settings(),
            serde_json::to_string_pretty(&parse(USER_FILE)).unwrap() + "\n",
            "the leaves go, and the objects the app created with them"
        );
    }

    #[test]
    fn uninstall_with_only_the_attribution_leaves_to_remove_still_runs() {
        let env = Env::new("uninstall-attribution");
        env.write_settings(USER_FILE);
        env.apply();
        let plan = preview_uninstall().expect("uninstall preview");
        assert!(plan.plan_fingerprint.is_some(), "the edit alone is work");
        // The preview names each value that goes, as the review of an update does.
        assert_eq!(
            plan.edited[0].details,
            [
                "~ settings.json attribution.commit (removed)",
                "~ settings.json attribution.pr (removed)"
            ]
        );
        let result = apply_uninstall(plan.plan_fingerprint, plan.preview_token).expect("uninstall");
        assert!(result.success, "uninstall: {}", result.message);
        assert_eq!(parse(&env.read_settings()), parse(USER_FILE));
        let plan = preview_uninstall().expect("uninstall preview");
        assert!(
            plan.plan_fingerprint.is_none(),
            "nothing of the app's is left"
        );
        assert!(plan.merged.is_empty() && plan.edited.is_empty());
    }

    #[test]
    fn uninstall_with_only_the_overrides_to_remove_still_runs() {
        let env = Env::new("uninstall-only");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        assert!(env.settings().exists());

        let plan = preview_uninstall().expect("uninstall preview");
        assert!(plan.plan_fingerprint.is_some(), "the edit alone is work");
        let result = apply_uninstall(plan.plan_fingerprint, plan.preview_token).expect("uninstall");
        assert!(result.success, "uninstall: {}", result.message);
        assert_eq!(parse(&env.read_settings()), parse(USER_FILE));
        let plan = preview_uninstall().expect("uninstall preview");
        assert!(
            plan.plan_fingerprint.is_none(),
            "nothing of the app's is left"
        );
    }

    #[test]
    fn a_target_that_is_off_and_owns_nothing_plans_nothing() {
        let env = Env::new("off");
        env.set_target(SURFACE, false);
        env.write_settings(USER_FILE);
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
        assert_eq!(env.read_settings(), USER_FILE);
        // A user who once had the attribution target on: the next Update takes the values out,
        // and then there is nothing left to plan.
        env.set_target(SURFACE, true);
        env.apply();
        env.set_target(SURFACE, false);
        assert!(
            preview_setup(vec![SURFACE.to_string()])
                .unwrap()
                .has_pending_changes
        );
        env.apply();
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
        assert_eq!(parse(&env.read_settings()), parse(USER_FILE));
    }

    const OVERRIDES_TARGET: &str = "claude_skill_overrides";
    const CODE_MODE_TARGET: &str = "claude_code_mode";

    #[test]
    fn code_mode_add_remove_and_undo_preserve_neighbours() {
        let env = Env::new("code-mode");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings("{\"env\":{\"FOO\":\"bar\"}}\n");
        let review = env.plan_text();
        assert!(!review.contains("bar"));
        assert!(!env.status_detail().contains("bar"));
        let plan = crate::claude_settings::plan(
            &env.settings(),
            crate::claude_settings::Wanted {
                code_mode: true,
                ..Default::default()
            },
            &Default::default(),
        );
        if let crate::claude_settings::Outcome::Write {
            leaves,
            content,
            expected_installed_digest,
        } = plan
        {
            assert!(content.contains("bar"));
            assert!(!format!("{leaves:?}{expected_installed_digest}").contains("bar"));
        } else {
            panic!("expected write");
        }
        env.apply();
        assert_eq!(
            parse(&env.read_settings())["env"],
            serde_json::json!({"FOO":"bar", "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1"})
        );
        assert_eq!(
            env.owned_paths(),
            vec!["env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"]
        );
        env.set_target(CODE_MODE_TARGET, false);
        let removed = env.apply();
        assert_eq!(
            parse(&env.read_settings())["env"],
            serde_json::json!({"FOO":"bar"})
        );
        assert!(
            rollback_setup_transaction(removed.transaction_id, false)
                .unwrap()
                .success
        );
        assert_eq!(
            parse(&env.read_settings())["env"]["CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"],
            "1"
        );
        assert_eq!(
            env.owned_paths(),
            vec!["env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"],
            "the undo owns again the leaf it put back, never the user's env"
        );
    }

    #[test]
    fn code_mode_undo_of_an_add_keeps_the_users_keys_and_a_later_change() {
        let env = Env::new("code-mode-undo-add");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings("{\"model\":\"x\"}\n");
        let added = env.apply();
        assert_eq!(
            env.owned_paths(),
            vec!["env", "env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"]
        );
        // A key the user puts into the env object the app created keeps the object.
        env.edit_settings(|config| {
            config["env"]["FOO"] = Value::String("bar".into());
        });
        let rolled = rollback_setup_transaction(added.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(
            parse(&env.read_settings()),
            parse("{\"model\":\"x\",\"env\":{\"FOO\":\"bar\"}}")
        );
        assert!(env.owned_paths().is_empty());

        // A value the user changed since the add is theirs: the undo leaves it.
        let added = env.apply();
        env.edit_settings(|config| {
            config["env"]["CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"] = Value::String("0".into());
        });
        let rolled = rollback_setup_transaction(added.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(
            parse(&env.read_settings())["env"],
            serde_json::json!({"FOO": "bar", "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE": "0"})
        );
        assert!(env.owned_paths().is_empty());
    }

    #[test]
    fn code_mode_undo_of_a_removal_puts_the_env_object_back_it_dropped() {
        let env = Env::new("code-mode-undo-drop");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings("{\"model\":\"x\"}\n");
        env.apply();
        env.set_target(CODE_MODE_TARGET, false);
        let removed = env.apply();
        assert_eq!(parse(&env.read_settings()), parse("{\"model\":\"x\"}"));
        assert!(env.owned_paths().is_empty());
        let rolled = rollback_setup_transaction(removed.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(
            parse(&env.read_settings()),
            parse("{\"model\":\"x\",\"env\":{\"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE\":\"1\"}}")
        );
        assert_eq!(
            env.owned_paths(),
            vec!["env", "env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"]
        );
    }

    #[test]
    fn code_mode_off_keeps_an_env_object_the_user_had_also_when_empty() {
        let env = Env::new("code-mode-users-env");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings("{\"env\":{}}\n");
        env.apply();
        assert_eq!(
            env.owned_paths(),
            vec!["env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"]
        );
        env.set_target(CODE_MODE_TARGET, false);
        env.apply();
        assert_eq!(env.read_settings(), "{\n  \"env\": {}\n}\n");
        assert!(env.owned_paths().is_empty());
    }

    #[test]
    fn uninstall_with_only_the_code_mode_leaf_to_remove_still_runs() {
        for before in [
            "{\"env\":{\"FOO\":\"bar\"},\"model\":\"x\"}\n",
            "{\"model\":\"x\"}\n",
        ] {
            let env = Env::new("uninstall-code-mode");
            env.set_target(SURFACE, false);
            env.set_target(CODE_MODE_TARGET, true);
            env.write_settings(before);
            env.apply();
            assert_eq!(
                parse(&env.read_settings())["env"]["CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"],
                "1"
            );

            let plan = preview_uninstall().expect("uninstall preview");
            assert!(plan.plan_fingerprint.is_some(), "the edit alone is work");
            assert_eq!(
                plan.edited[0].details,
                ["~ settings.json env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE (removed)"]
            );
            assert!(!serde_json::to_string(&plan).unwrap().contains("bar"));
            let result =
                apply_uninstall(plan.plan_fingerprint, plan.preview_token).expect("uninstall");
            assert!(result.success, "uninstall: {}", result.message);
            assert_eq!(parse(&env.read_settings()), parse(before));
            let plan = preview_uninstall().expect("uninstall preview");
            assert!(
                plan.plan_fingerprint.is_none(),
                "nothing of the app's is left"
            );
        }
    }

    #[test]
    fn code_mode_created_object_and_undo() {
        let env = Env::new("code-mode-new");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        let applied = env.apply();
        assert_eq!(
            parse(&env.read_settings()),
            serde_json::json!({"env":{"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE":"1"}})
                .as_object()
                .unwrap()
                .clone()
        );
        assert_eq!(
            env.owned_paths(),
            vec!["env", "env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"]
        );
        assert!(
            rollback_setup_transaction(applied.transaction_id, false)
                .unwrap()
                .success
        );
        assert!(!env.settings().exists());
        assert!(env.owned_paths().is_empty());
    }

    #[test]
    fn code_mode_respects_user_values_and_type() {
        let env = Env::new("code-mode-user");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        for value in ["0", "1"] {
            let text =
                format!("{{\"env\":{{\"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE\":\"{value}\"}}}}");
            env.write_settings(&text);
            assert_eq!(env.planned().kind, OperationKind::NoChange);
            env.assert_nothing_to_apply();
            assert!(env.owned_paths().is_empty());
            assert_eq!(env.read_settings(), text);
            let status = env.status_detail();
            assert!(
                status.contains(
                    "you set CLAUDE_CODE_EXPERIMENTAL_CODE_MODE yourself; Riggverk leaves it as is"
                ),
                "{status}"
            );
            assert!(!status.contains("Code Mode on"), "{status}");
        }
        env.write_settings("{\"env\":\"bar\"}");
        assert_eq!(env.planned().kind, OperationKind::Conflict);
        let status = env.status_detail();
        assert!(
            status.contains("settings.json: env has an unexpected type; the app writes nothing")
        );
        assert!(!status.contains("bar"), "{status}");
        assert_eq!(env.read_settings(), "{\"env\":\"bar\"}");
    }

    #[test]
    fn code_mode_undo_never_deletes_a_file_it_created_once_the_user_added_to_env() {
        let env = Env::new("code-mode-undo-create");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        let applied = env.apply();
        env.edit_settings(|config| {
            config["env"]["FOO"] = Value::String("bar".into());
        });
        let rolled = rollback_setup_transaction(applied.transaction_id, false).expect("rollback");
        assert!(!rolled.success);
        assert!(!rolled.message.contains("bar"), "{}", rolled.message);
        assert_eq!(parse(&env.read_settings())["env"]["FOO"], "bar");
    }

    #[test]
    fn code_mode_a_key_added_to_env_after_the_preview_stops_the_apply() {
        let env = Env::new("code-mode-stale");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings("{\"env\":{\"FOO\":\"bar\"}}\n");
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        let later = "{\"env\":{\"FOO\":\"bar\",\"BAZ\":\"qux\"}}\n";
        env.write_settings(later);
        let Err(error) = apply_setup(
            vec![SURFACE.to_string()],
            false,
            plan.plan_fingerprint,
            plan.preview_token,
        ) else {
            panic!("a stale review is refused");
        };
        assert!(error.contains("fingerprint"), "{error}");
        assert!(!error.contains("bar") && !error.contains("qux"), "{error}");
        assert_eq!(env.read_settings(), later);
        assert!(env.owned_paths().is_empty());
    }

    #[test]
    fn code_mode_removal_respects_changed_values_and_later_keys() {
        let env = Env::new("code-mode-later");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        env.apply();
        env.write_settings(
            "{\"env\":{\"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE\":\"1\",\"FOO\":\"bar\"}}\n",
        );
        env.set_target(CODE_MODE_TARGET, false);
        env.apply();
        assert_eq!(
            parse(&env.read_settings())["env"],
            serde_json::json!({"FOO":"bar"})
        );
        env.set_target(CODE_MODE_TARGET, true);
        env.apply();
        env.write_settings(
            "{\"env\":{\"CLAUDE_CODE_EXPERIMENTAL_CODE_MODE\":\"0\",\"FOO\":\"bar\"}}\n",
        );
        // The value the user changed is theirs: the status no longer says Code Mode is on.
        let status = env.status_detail();
        assert!(
            status.contains(
                "you set CLAUDE_CODE_EXPERIMENTAL_CODE_MODE yourself; Riggverk leaves it as is"
            ),
            "{status}"
        );
        assert!(!status.contains("Code Mode on"), "{status}");
        env.set_target(CODE_MODE_TARGET, false);
        assert_eq!(env.planned().kind, OperationKind::NoChange);
        assert_eq!(
            parse(&env.read_settings())["env"]["CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"],
            "0"
        );
    }

    #[test]
    fn code_mode_shares_one_write_with_other_groups() {
        let env = Env::new("code-mode-groups");
        env.set_target(OVERRIDES_TARGET, true);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        let config = parse(&env.read_settings());
        assert_eq!(config["attribution"], hidden());
        assert_eq!(config["skillOverrides"], all_overrides());
        assert_eq!(
            config["env"],
            serde_json::json!({"FOO": "1", "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE": "1"})
        );
        let paths = env.owned_paths();
        for path in [
            "attribution",
            "attribution.commit",
            "skillOverrides",
            "skillOverrides.retro",
            "env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE",
        ] {
            assert!(paths.contains(&path.to_string()), "{path}");
        }
        assert!(
            !paths.contains(&"env".to_string()),
            "the user's env is not the app's"
        );

        // Each group follows its own target: Code Mode off takes out its leaf alone.
        env.set_target(CODE_MODE_TARGET, false);
        env.apply();
        let config = parse(&env.read_settings());
        assert_eq!(config["attribution"], hidden());
        assert_eq!(config["skillOverrides"], all_overrides());
        assert_eq!(config["env"], serde_json::json!({"FOO": "1"}));
        let after = env.owned_paths();
        assert_eq!(
            after,
            paths
                .into_iter()
                .filter(|path| path != "env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE")
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn code_mode_off_drops_its_empty_object() {
        let env = Env::new("code-mode-drop");
        env.set_target(SURFACE, false);
        env.set_target(CODE_MODE_TARGET, true);
        assert!(env.status_detail().contains("turns on Code Mode · sets env.CLAUDE_CODE_EXPERIMENTAL_CODE_MODE in ~/.claude/settings.json · other settings stay"));
        env.apply();
        assert!(env.status_detail().contains("Code Mode on"));
        env.assert_nothing_to_apply();
        env.set_target(CODE_MODE_TARGET, false);
        env.apply();
        assert!(parse(&env.read_settings()).is_empty());
        assert!(env.owned_paths().is_empty());
        env.assert_nothing_to_apply();
    }
    /// The skills that start only when asked for, in the order the app writes them.
    const ON_REQUEST: [&str; 6] = [
        "grill-me",
        "retro",
        "orchestrate",
        "adversarial-implementation",
        "adversarial-review",
        "adversarial-test",
    ];

    impl Env {
        fn set_target(&self, id: &str, on: bool) {
            let mut settings = crate::settings::load();
            settings.enabled_target_ids.retain(|enabled| enabled != id);
            if on {
                settings.enabled_target_ids.push(id.to_string());
            }
            settings.enabled_target_ids =
                crate::agent_targets::normalize_enabled_ids(&settings.enabled_target_ids);
            crate::settings::save_with_revision_check(settings, None).expect("settings");
        }

        /// The record of settings.json as the state file holds it, read as plain JSON.
        fn raw_record(&self) -> Option<Value> {
            let identity = artifact_identity(&ArtifactId::ClaudeSettings);
            let raw =
                fs::read_to_string(crate::managed_state::managed_state_path(&self.ws)).ok()?;
            let state: Value = serde_json::from_str(&raw).ok()?;
            state["artifacts"]
                .as_array()?
                .iter()
                .find(|record| record["identity"] == identity.as_str())
                .cloned()
        }

        fn owned_paths(&self) -> Vec<String> {
            self.raw_record()
                .and_then(|record| record["owned_values"].as_object().cloned())
                .map(|owned| owned.keys().cloned().collect())
                .unwrap_or_default()
        }

        fn status_detail(&self) -> String {
            crate::installation_status::status_for_surfaces(
                &[SetupSurfaceId::ClaudeConfig],
                &self.ws,
                &self.home,
            )
            .expect("status")
            .surfaces[0]
                .detail
                .clone()
        }
    }

    fn overrides_of(text: &str) -> Map<String, Value> {
        parse(text)
            .get("skillOverrides")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }

    fn all_overrides() -> Value {
        Value::Object(
            ON_REQUEST
                .iter()
                .map(|name| (name.to_string(), Value::String("name-only".into())))
                .collect(),
        )
    }

    #[test]
    fn release_upgrade_removes_only_the_retired_override_and_reports_it() {
        let env = Env::new("rc-retired-override");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        // 2026.12.4 wrote a seventh override and tracked its digest.
        env.edit_settings(|config| {
            config["skillOverrides"]["raise-the-bar"] = Value::String("name-only".into());
        });
        env.edit_record(|record| {
            record["owned_values"]["skillOverrides.raise-the-bar"] =
                record["owned_values"]["skillOverrides.retro"].clone();
        });
        let previous = parse(&env.read_settings());
        let detail = env.status_detail();
        assert!(!detail.contains("overrides off"), "{detail}");
        assert!(detail.contains("retired skill"), "{detail}");
        let updated = env.apply();
        assert_eq!(
            parse(&env.read_settings())["skillOverrides"],
            all_overrides()
        );
        env.assert_nothing_to_apply();
        let rolled = rollback_setup_transaction(updated.transaction_id, false).unwrap();
        assert!(rolled.success);
        assert_eq!(parse(&env.read_settings()), previous);
    }

    #[test]
    fn release_upgrade_refuses_unknown_claude_paths_before_undo() {
        let env = Env::new("rc-undo-paths");
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings(USER_FILE);
        let id = env.apply().transaction_id;
        let installed = env.read_settings();
        let manifest = env
            .base
            .join("backups/setup")
            .join(&id)
            .join("manifest.json");
        let raw: Value = serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        for path in [
            "env.UNMANAGED",
            "attribution.other",
            "skillOverrides.personal",
        ] {
            for group in ["added", "removed"] {
                let mut changed = raw.clone();
                changed["operations"][0]["settings_leaves"][group]
                    .as_array_mut()
                    .unwrap()
                    .push(Value::String(path.into()));
                fs::write(&manifest, serde_json::to_vec_pretty(&changed).unwrap()).unwrap();
                for dry in [true, false] {
                    let result = rollback_setup_transaction(id.clone(), dry).unwrap();
                    assert!(!result.success, "unexpectedly accepted {group}");
                    assert!(result.message.contains("invalid Claude settings path"));
                    assert_eq!(env.read_settings(), installed);
                }
            }
        }
    }

    #[test]
    fn the_overrides_are_added_beside_the_users_keys_and_the_attribution_keys() {
        let env = Env::new("overrides-add");
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        let review = env.plan_text();
        for line in ATTRIBUTION_ADDED {
            assert!(review.contains(line), "{line}: {review}");
        }
        for name in ON_REQUEST {
            let line = format!("~ settings.json skillOverrides.{name} (added)");
            assert!(review.contains(&line), "{line}: {review}");
        }
        env.apply();

        let installed = parse(&env.read_settings());
        assert_eq!(
            keys(&installed),
            [
                "env",
                "permissions",
                "hooks",
                "model",
                "attribution",
                "skillOverrides"
            ]
        );
        for (key, value) in &parse(USER_FILE) {
            assert_eq!(installed.get(key), Some(value), "{key} kept");
        }
        assert_eq!(installed.get("attribution"), Some(&hidden()));
        assert_eq!(installed.get("skillOverrides"), Some(&all_overrides()));
        // The record holds a digest per leaf the app wrote, and the object it created; never a value.
        let mut expected: Vec<String> = ON_REQUEST
            .iter()
            .map(|name| format!("skillOverrides.{name}"))
            .collect();
        expected.extend(
            [
                "skillOverrides",
                "attribution",
                "attribution.commit",
                "attribution.pr",
            ]
            .map(String::from),
        );
        expected.sort();
        assert_eq!(env.owned_paths(), expected);
        let state = fs::read_to_string(crate::managed_state::managed_state_path(&env.ws)).unwrap();
        assert!(!state.contains("name-only"), "{state}");
        assert_eq!(env.record(), Some(env.source_digest()), "attribution owned");
        assert_eq!(env.planned().kind, OperationKind::NoChange);
    }

    #[test]
    fn the_overrides_alone_are_added_while_the_attribution_target_is_off() {
        let env = Env::new("overrides-alone");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        let review = env.plan_text();
        assert!(!review.contains("attribution"), "{review}");
        let result = env.apply();
        let installed = parse(&env.read_settings());
        assert_eq!(
            installed.get("attribution"),
            None,
            "attribution is not written"
        );
        assert_eq!(installed.get("skillOverrides"), Some(&all_overrides()));
        assert_ne!(
            env.record(),
            Some(env.source_digest()),
            "attribution not owned"
        );
        assert_eq!(env.planned().kind, OperationKind::NoChange);

        // Undo of the add removes the leaves and the object the apply created.
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(env.read_settings(), USER_FILE);
    }

    #[test]
    fn hidden_attribution_of_the_users_is_never_adopted_through_an_override_write() {
        let env = Env::new("overrides-not-adopted");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        let text = "{\"attribution\":{\"commit\":\"\",\"pr\":\"\"},\"model\":\"x\"}\n";
        env.write_settings(text);
        env.apply();
        assert_ne!(env.record(), Some(env.source_digest()));
        // Turning the attribution target on later finds the user's own values.
        env.set_target(SURFACE, true);
        assert_eq!(env.planned().kind, OperationKind::Manual);
        env.apply_rules();
        assert_ne!(env.record(), Some(env.source_digest()));
    }

    #[test]
    fn a_value_the_user_set_for_one_of_the_skills_is_never_written_recorded_or_removed() {
        let env = Env::new("overrides-users");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        let text = "{\n  \"skillOverrides\": {\n    \"retro\": \"off\",\n    \"grill-me\": \"name-only\",\n    \"my-skill\": \"off\"\n  }\n}\n";
        env.write_settings(text);
        let review = env.plan_text();
        assert!(!review.contains("skillOverrides.retro"), "{review}");
        assert!(!review.contains("skillOverrides.grill-me"), "{review}");
        env.apply();
        let overrides = overrides_of(&env.read_settings());
        assert_eq!(overrides.get("retro"), Some(&Value::String("off".into())));
        assert_eq!(
            overrides.get("my-skill"),
            Some(&Value::String("off".into()))
        );
        assert_eq!(overrides.len(), ON_REQUEST.len() + 1);
        let owned = env.owned_paths();
        assert_eq!(owned.len(), ON_REQUEST.len() - 2, "{owned:?}");
        for path in [
            "skillOverrides",
            "skillOverrides.retro",
            "skillOverrides.grill-me",
        ] {
            assert!(!owned.contains(&path.to_string()), "{path}: {owned:?}");
        }

        // Off: only the entries the app wrote go; the user's three and the object stay.
        env.set_target(OVERRIDES_TARGET, false);
        let review = env.plan_text();
        assert!(
            !review.contains("skillOverrides.retro")
                && !review.contains("skillOverrides.grill-me")
                && review.contains("~ settings.json skillOverrides.orchestrate (removed)"),
            "{review}"
        );
        env.apply();
        assert_eq!(parse(&env.read_settings()), parse(text));
        assert!(env.owned_paths().is_empty());
        assert_eq!(env.planned().kind, OperationKind::NoChange);
    }

    #[test]
    fn turning_the_target_off_removes_only_the_apps_leaves_with_attribution_on() {
        let env = Env::new("overrides-off-attribution-on");
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        // The user adds a key of their own to the object the app created.
        let mut config = parse(&env.read_settings());
        if let Some(Value::Object(overrides)) = config.get_mut("skillOverrides") {
            overrides.insert("mine".into(), Value::String("off".into()));
            // and changes one of the app's values: it is theirs from then on.
            overrides.insert("retro".into(), Value::String("off".into()));
        }
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());

        env.set_target(OVERRIDES_TARGET, false);
        assert_eq!(env.planned().kind, OperationKind::Update);
        let review = env.plan_text();
        for name in ON_REQUEST.iter().filter(|name| **name != "retro") {
            let line = format!("~ settings.json skillOverrides.{name} (removed)");
            assert!(review.contains(&line), "{line}: {review}");
        }
        assert!(!review.contains("skillOverrides.retro"), "{review}");
        assert!(!review.contains("attribution."), "{review}");
        let result = env.apply();
        let after = parse(&env.read_settings());
        assert_eq!(after.get("attribution"), Some(&hidden()));
        assert_eq!(
            after.get("skillOverrides"),
            Some(&serde_json::json!({"retro": "off", "mine": "off"}))
        );
        assert_eq!(
            env.record(),
            Some(env.source_digest()),
            "attribution still owned"
        );
        assert_eq!(env.planned().kind, OperationKind::NoChange);

        // Undo of the strip puts the app's leaves back, whatever else changed since.
        let mut config = parse(&env.read_settings());
        config.insert("theme".into(), Value::String("dark".into()));
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(restored.get("theme"), Some(&Value::String("dark".into())));
        let overrides = overrides_of(&env.read_settings());
        assert_eq!(overrides.len(), ON_REQUEST.len() + 1, "{overrides:?}");
        assert_eq!(overrides.get("retro"), Some(&Value::String("off".into())));
        assert_eq!(
            overrides.get("grill-me"),
            Some(&Value::String("name-only".into()))
        );
    }

    #[test]
    fn turning_the_target_off_removes_the_apps_leaves_with_attribution_off_too() {
        let env = Env::new("overrides-off-retiring");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        env.set_target(OVERRIDES_TARGET, false);

        // Both targets are off, the record still owns values: the surface is still planned.
        assert_eq!(
            env.status_detail(),
            "off · Riggverk's values are removed at the next update"
        );
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(plan.has_pending_changes, "{}", env.plan_text());
        let review = env.plan_text();
        assert!(
            review.contains("~ settings.json skillOverrides.retro (removed)"),
            "{review}"
        );
        let result = env.apply();
        assert_eq!(
            env.read_settings(),
            USER_FILE,
            "the created object goes too"
        );

        // Nothing owned any more: the surface is off again.
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);

        // Undo of the strip brings the leaves back.
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(
            parse(&env.read_settings()).get("skillOverrides"),
            Some(&all_overrides())
        );
    }

    #[test]
    fn turning_the_claude_harness_off_removes_nothing() {
        let env = Env::new("overrides-harness-off");
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        let installed = env.read_settings();
        let mut settings = crate::settings::load();
        settings
            .enabled_harness_ids
            .retain(|id| *id != crate::agent_targets::HarnessId::Claude);
        crate::settings::save_with_revision_check(settings, None).expect("settings");
        let plan = preview_setup(Vec::new()).expect("preview");
        assert!(plan
            .operations
            .iter()
            .all(|op| op.surface != SetupSurfaceId::ClaudeConfig));
        assert_eq!(env.read_settings(), installed);
    }

    /// How the user breaks the file after the app wrote its leaves.
    #[derive(Clone, Copy)]
    enum Break {
        EnvString,
        OverridesString,
        TrailingComma,
    }

    /// What an uninstall did with a file the user broke after the app wrote its leaves.
    struct AfterBreak {
        /// The preview lists the file as left in place, or as edited.
        merged: bool,
        edited: bool,
        /// The file before and after the uninstall.
        broken: String,
        file: String,
        /// The owned paths before and after the uninstall.
        before: Vec<String>,
        after: Vec<String>,
    }

    /// Writes the leaves of `targets` beside an `env` key of the user's, breaks the file as
    /// `change` says, and runs the uninstall.
    fn uninstall_after_break(label: &str, targets: &[&str], change: Break) -> AfterBreak {
        let env = Env::new(label);
        env.set_target(SURFACE, false);
        for target in targets {
            env.set_target(target, true);
        }
        env.write_settings("{\"env\":{\"FOO\":\"users-value\"},\"model\":\"x\"}\n");
        // The rules file is removable, so the uninstall has something to remove.
        env.apply_surfaces(&[SURFACE, "claude_rules"]);
        let installed = env.read_settings();
        let mut config = parse(&installed);
        let broken = match change {
            Break::EnvString => {
                config.insert("env".into(), Value::String("x".into()));
                serde_json::to_string_pretty(&Value::Object(config)).unwrap()
            }
            Break::OverridesString => {
                config.insert("skillOverrides".into(), Value::String("x".into()));
                serde_json::to_string_pretty(&Value::Object(config)).unwrap()
            }
            Break::TrailingComma => installed.trim_end().trim_end_matches('}').to_string() + ",}\n",
        };
        env.write_settings(&broken);
        let before = env.owned_paths();
        let plan = preview_uninstall().expect("uninstall preview");
        let shown = serde_json::to_string(&plan).unwrap();
        assert!(!shown.contains("users-value"), "no file text: {shown}");
        let path = env.settings().display().to_string();
        let merged = plan.merged.iter().any(|item| item.path == path);
        let edited = plan.edited.iter().any(|item| item.path == path);
        let result = apply_uninstall(plan.plan_fingerprint, plan.preview_token).expect("uninstall");
        assert!(result.success, "uninstall: {}", result.message);
        AfterBreak {
            merged,
            edited,
            broken,
            file: env.read_settings(),
            before,
            after: env.owned_paths(),
        }
    }

    #[test]
    fn uninstall_tells_of_a_code_mode_leaf_it_cannot_take_out() {
        // `env` is no longer an object: the leaf is gone, so nothing of the app's is left.
        let run = uninstall_after_break("un-cm-env", &[CODE_MODE_TARGET], Break::EnvString);
        assert!(!run.merged && !run.edited);
        assert_eq!(run.file, run.broken);
        assert!(run.after.is_empty());
        // A `skillOverrides` of another type is no concern of the Code Mode leaf: it goes.
        let run = uninstall_after_break("un-cm-ov", &[CODE_MODE_TARGET], Break::OverridesString);
        assert!(run.edited && !run.merged);
        assert!(!run.file.contains("CLAUDE_CODE_EXPERIMENTAL_CODE_MODE"));
        assert!(run.after.is_empty());
        // A file that is not strict JSON keeps the leaf: listed as left in place, still owned.
        let run = uninstall_after_break("un-cm-json", &[CODE_MODE_TARGET], Break::TrailingComma);
        assert!(run.merged && !run.edited);
        assert_eq!(run.file, run.broken);
        assert_eq!(run.after, run.before);
    }

    #[test]
    fn uninstall_tells_of_override_leaves_it_cannot_take_out() {
        let run = uninstall_after_break("un-ov-ov", &[OVERRIDES_TARGET], Break::OverridesString);
        assert!(!run.merged && !run.edited);
        assert_eq!(run.file, run.broken);
        assert!(run.after.is_empty());
        let run = uninstall_after_break("un-ov-env", &[OVERRIDES_TARGET], Break::EnvString);
        assert!(run.edited && !run.merged);
        assert!(overrides_of(&run.file).is_empty());
        assert!(run.after.is_empty());
        let run = uninstall_after_break("un-ov-json", &[OVERRIDES_TARGET], Break::TrailingComma);
        assert!(run.merged && !run.edited);
        assert_eq!(run.file, run.broken);
        assert_eq!(run.after, run.before);
    }

    #[test]
    fn uninstall_tells_of_overrides_an_env_of_another_type_keeps_in_place() {
        let run = uninstall_after_break(
            "un-both-env",
            &[OVERRIDES_TARGET, CODE_MODE_TARGET],
            Break::EnvString,
        );
        assert!(run.merged && !run.edited);
        assert_eq!(run.file, run.broken);
        let overrides: Vec<String> = run
            .before
            .into_iter()
            .filter(|path| !path.starts_with("env"))
            .collect();
        assert_eq!(
            run.after, overrides,
            "the Code Mode leaf is gone, the overrides stay owned"
        );
    }

    #[test]
    fn a_change_to_the_file_after_the_preview_stops_the_apply_and_the_uninstall() {
        let env = Env::new("overrides-stale");
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        let mut config = parse(USER_FILE);
        config.insert("skillOverrides".into(), serde_json::json!({"retro": "off"}));
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        let Err(error) = apply_setup(
            vec![SURFACE.to_string()],
            false,
            plan.plan_fingerprint,
            plan.preview_token,
        ) else {
            panic!("a stale review is refused");
        };
        assert!(error.contains("fingerprint"), "{error}");
        assert!(!env.read_settings().contains("grill-me"));

        env.apply_surfaces(&[SURFACE, "claude_rules"]);
        let plan = preview_uninstall().expect("uninstall preview");
        let mut config = parse(&env.read_settings());
        config.insert("theme".into(), Value::String("dark".into()));
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        let Err(error) = apply_uninstall(plan.plan_fingerprint, plan.preview_token) else {
            panic!("a stale uninstall is refused");
        };
        assert!(error.contains("changed since preview"), "{error}");
        assert!(env.read_settings().contains("grill-me"));
    }

    #[test]
    fn undo_of_an_add_takes_the_leaves_out_and_keeps_a_later_edit() {
        let env = Env::new("overrides-undo-add");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        let result = env.apply();
        assert_eq!(env.owned_paths().len(), ON_REQUEST.len() + 1);
        let mut config = parse(&env.read_settings());
        config.insert("theme".into(), Value::String("dark".into()));
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(
            keys(&restored),
            ["env", "permissions", "hooks", "model", "theme"],
            "the leaves and the object the apply created are gone"
        );
        assert!(env.owned_paths().is_empty(), "the record is as before");
    }

    #[test]
    fn a_conflict_keeps_a_retiring_surface_in_view_with_its_reason() {
        let env = Env::new("overrides-retiring-conflict");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        env.set_target(OVERRIDES_TARGET, false);
        let text = env
            .read_settings()
            .replacen('{', "{\n  // SECRET-MARKER", 1);
        env.write_settings(&text);
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(!plan.has_pending_changes);
        let review = env.plan_text();
        assert!(review.contains("the file has comments"), "{review}");
        assert!(!review.contains("SECRET-MARKER"), "{review}");
        assert_eq!(env.read_settings(), text);
    }

    #[test]
    fn undo_of_an_attribution_write_keeps_an_override_the_user_added_since() {
        let env = Env::new("undo-keeps-users-override");
        env.write_settings(USER_FILE);
        let result = env.apply();
        let mut config = parse(&env.read_settings());
        config.insert(
            "skillOverrides".into(),
            serde_json::json!({"retro": "name-only"}),
        );
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(restored.get("attribution"), None, "the app's values go");
        assert_eq!(
            restored.get("skillOverrides"),
            Some(&serde_json::json!({"retro": "name-only"})),
            "the user's override stays"
        );
    }

    #[test]
    fn undo_never_puts_back_an_override_of_the_users_they_deleted_since() {
        for overrides_on in [false, true] {
            let env = Env::new("undo-keeps-users-deletion");
            env.set_target(OVERRIDES_TARGET, overrides_on);
            let mut config = parse(USER_FILE);
            config.insert(
                "skillOverrides".into(),
                serde_json::json!({"retro": "name-only"}),
            );
            env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
            let result = env.apply();
            let mut config = parse(&env.read_settings());
            if let Some(Value::Object(overrides)) = config.get_mut("skillOverrides") {
                overrides.shift_remove("retro");
            }
            env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());

            let rolled =
                rollback_setup_transaction(result.transaction_id, false).expect("rollback");
            assert!(rolled.success, "rollback: {}", rolled.message);
            assert_eq!(
                parse(&env.read_settings()).get("skillOverrides"),
                Some(&serde_json::json!({})),
                "overrides on: {overrides_on}"
            );
        }
    }

    #[test]
    fn a_leaf_the_user_changed_is_theirs_even_after_they_change_it_back() {
        let env = Env::new("overrides-ownership-ends");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        let set_retro = |value: &str| {
            let mut config = parse(&env.read_settings());
            if let Some(Value::Object(overrides)) = config.get_mut("skillOverrides") {
                overrides.insert("retro".into(), Value::String(value.into()));
            }
            env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        };
        set_retro("off");
        // Any later apply sees the change, even one of another surface.
        env.apply_rules();
        assert!(!env
            .owned_paths()
            .contains(&"skillOverrides.retro".to_string()));
        set_retro("name-only");
        env.set_target(OVERRIDES_TARGET, false);
        env.apply();
        assert_eq!(
            overrides_of(&env.read_settings()),
            *serde_json::json!({"retro": "name-only"})
                .as_object()
                .unwrap()
        );
    }

    #[test]
    fn an_edit_outside_attribution_after_the_preview_is_merged_as_before() {
        let env = Env::new("attribution-edit-after-preview");
        env.write_settings(USER_FILE);
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        let mut config = parse(USER_FILE);
        config.insert("model".into(), Value::String("sonnet".into()));
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        let result = apply_setup(
            vec![SURFACE.to_string()],
            false,
            plan.plan_fingerprint,
            plan.preview_token,
        )
        .expect("apply");
        assert!(result.success, "apply: {}", result.message);
        let installed = parse(&env.read_settings());
        assert_eq!(
            installed.get("model"),
            Some(&Value::String("sonnet".into()))
        );
        assert_eq!(installed.get("attribution"), Some(&hidden()));
    }

    #[test]
    fn an_attribution_write_shows_exactly_one_line_per_leaf() {
        let env = Env::new("attribution-lines");
        assert_eq!(
            env.details(),
            [
                "+ ~/.claude/settings.json (new file)",
                "~ settings.json attribution.commit (added)",
                "~ settings.json attribution.pr (added)"
            ]
        );
        env.write_settings(USER_FILE);
        assert_eq!(env.details(), ATTRIBUTION_ADDED);
    }

    #[test]
    fn a_file_the_app_created_stays_when_a_strip_empties_it() {
        let env = Env::new("overrides-created-file");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        assert_eq!(env.planned().kind, OperationKind::Create);
        env.apply();
        assert_eq!(overrides_of(&env.read_settings()).len(), ON_REQUEST.len());
        env.set_target(OVERRIDES_TARGET, false);
        env.apply();
        assert_eq!(env.read_settings(), "{}\n");
    }

    #[test]
    fn a_record_without_owned_values_owns_attribution_and_no_override() {
        let env = Env::new("overrides-old-record");
        env.write_settings(USER_FILE);
        env.apply();
        // The user writes one of the values by hand; the record is as an older version
        // wrote it.
        env.make_legacy();
        let mut config = parse(&env.read_settings());
        config.insert(
            "skillOverrides".into(),
            serde_json::json!({"retro": "name-only"}),
        );
        env.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        assert!(env
            .raw_record()
            .expect("record")
            .get("owned_values")
            .is_none());
        assert_eq!(env.planned().kind, OperationKind::NoChange);
        env.set_target(OVERRIDES_TARGET, true);
        env.apply();
        assert!(!env
            .owned_paths()
            .contains(&"skillOverrides.retro".to_string()));
        env.set_target(OVERRIDES_TARGET, false);
        env.apply();
        assert_eq!(
            overrides_of(&env.read_settings()),
            *serde_json::json!({"retro": "name-only"})
                .as_object()
                .unwrap()
        );
        assert_eq!(env.record(), Some(env.source_digest()));
    }

    #[test]
    fn a_skill_overrides_value_that_is_not_an_object_is_a_conflict() {
        let env = Env::new("overrides-type");
        env.apply_rules();
        let text = "{\"skillOverrides\": \"SECRET-MARKER\"}\n";
        env.write_settings(text);
        // Without the target the key is none of the app's business.
        assert_eq!(env.planned().kind, OperationKind::Update);
        env.set_target(OVERRIDES_TARGET, true);
        assert_eq!(env.planned().kind, OperationKind::Conflict);
        let review = env.plan_text();
        assert!(
            review.contains(
                "settings.json: skillOverrides has an unexpected type; the app writes nothing"
            ),
            "{review}"
        );
        assert!(!review.contains("SECRET-MARKER"), "{review}");
        let shown = serde_json::to_string(
            &crate::installation_status::status_for_surfaces(
                &[SetupSurfaceId::ClaudeConfig],
                &env.ws,
                &env.home,
            )
            .unwrap(),
        )
        .unwrap();
        assert!(!shown.contains("SECRET-MARKER"), "{shown}");
        env.assert_nothing_to_apply();
        assert_eq!(env.read_settings(), text);
    }

    impl Env {
        /// Rewrites the record of settings.json with `edit`, as another version could have
        /// written it.
        fn edit_record(&self, edit: impl FnOnce(&mut serde_json::Map<String, Value>)) {
            let identity = artifact_identity(&ArtifactId::ClaudeSettings);
            let path = crate::managed_state::managed_state_path(&self.ws);
            let mut state: Value =
                serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            let record = state["artifacts"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|record| record["identity"] == identity.as_str())
                .and_then(Value::as_object_mut)
                .expect("record");
            edit(record);
            crate::managed_state::write_managed_state_raw_atomic(
                &self.ws,
                &serde_json::to_vec_pretty(&state).unwrap(),
            )
            .unwrap();
        }

        /// The record as 2026.11.14 writes it: the hash alone, no `owned_values`.
        fn make_legacy(&self) {
            self.edit_record(|record| {
                record.remove("owned_values");
            });
        }

        /// The record as the version with the overrides alone writes it: the hash says whether
        /// the attribution values are owned, `owned_values` holds the overrides only.
        fn drop_attribution_entries(&self) {
            self.edit_record(|record| {
                if let Some(Value::Object(owned)) = record.get_mut("owned_values") {
                    owned.retain(|path, _| path.starts_with("skillOverrides"));
                }
            });
        }

        fn attribution_paths(&self) -> Vec<String> {
            self.owned_paths()
                .into_iter()
                .filter(|path| path.starts_with("attribution"))
                .collect()
        }

        fn edit_settings(&self, edit: impl FnOnce(&mut Map<String, Value>)) {
            let mut config = parse(&self.read_settings());
            edit(&mut config);
            self.write_settings(&serde_json::to_string_pretty(&Value::Object(config)).unwrap());
        }
    }

    const ALL_ATTRIBUTION: [&str; 3] = ["attribution", "attribution.commit", "attribution.pr"];
    const ATTRIBUTION_LEAVES: [&str; 2] = ["attribution.commit", "attribution.pr"];
    const ATTRIBUTION_REMOVED: [&str; 2] = [
        "~ settings.json attribution.commit (removed)",
        "~ settings.json attribution.pr (removed)",
    ];

    #[test]
    fn install_records_both_attribution_leaves_and_the_object_it_created() {
        let env = Env::new("attribution-record");
        env.write_settings(USER_FILE);
        env.apply();
        assert_eq!(env.attribution_paths(), ALL_ATTRIBUTION);
        assert_eq!(env.record(), Some(env.source_digest()));
        assert_eq!(env.planned().kind, OperationKind::NoChange);

        // An object that was there before is the user's; only the leaves are recorded.
        drop(env);
        let env = Env::new("attribution-record-object");
        env.write_settings("{\"attribution\": {\"sessionUrl\": true}}\n");
        env.apply();
        assert_eq!(env.attribution_paths(), ATTRIBUTION_LEAVES);
    }

    #[test]
    fn the_status_names_every_group_a_write_removes() {
        let env = Env::new("groups-off");
        env.set_target(OVERRIDES_TARGET, true);
        env.set_target(CODE_MODE_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        env.set_target(OVERRIDES_TARGET, false);
        env.set_target(CODE_MODE_TARGET, false);

        assert_eq!(
            env.status_detail(),
            "skill overrides off · Code Mode off · Riggverk's values are removed at the next update"
        );
    }

    #[test]
    fn turning_claude_config_off_removes_both_leaves_and_the_object_it_created() {
        for overrides_on in [false, true] {
            let env = Env::new("attribution-off");
            env.set_target(OVERRIDES_TARGET, overrides_on);
            env.write_settings(USER_FILE);
            env.apply();
            env.set_target(SURFACE, false);

            assert_eq!(
                env.status_detail(),
                if overrides_on {
                    "attribution off · Riggverk's values are removed at the next update"
                } else {
                    "off · Riggverk's values are removed at the next update"
                }
            );
            assert_eq!(
                env.details(),
                ATTRIBUTION_REMOVED,
                "overrides on: {overrides_on}"
            );
            env.apply();
            let after = parse(&env.read_settings());
            assert_eq!(
                after.get("attribution"),
                None,
                "overrides on: {overrides_on}"
            );
            for (key, value) in &parse(USER_FILE) {
                assert_eq!(after.get(key), Some(value), "{key} kept");
            }
            if overrides_on {
                assert_eq!(after.get("skillOverrides"), Some(&all_overrides()));
                assert_eq!(env.planned().kind, OperationKind::NoChange);
            } else {
                assert_eq!(after, parse(USER_FILE));
                let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
                assert!(plan.operations.is_empty() && !plan.has_pending_changes);
            }
            assert!(env.attribution_paths().is_empty());
            assert_ne!(env.record(), Some(env.source_digest()));
        }
    }

    #[test]
    fn a_leaf_the_user_changed_is_kept_and_the_other_is_removed_alone() {
        let env = Env::new("attribution-one-leaf");
        env.write_settings(USER_FILE);
        env.apply();
        env.edit_settings(|config| {
            config["attribution"]["commit"] = Value::String("mine".into());
        });
        env.set_target(SURFACE, false);
        assert_eq!(env.details(), ["~ settings.json attribution.pr (removed)"]);
        env.apply();
        assert_eq!(
            parse(&env.read_settings()).get("attribution"),
            Some(&serde_json::json!({"commit": "mine"}))
        );
        // The object the app created is still its own; no leaf is.
        assert_eq!(env.attribution_paths(), ["attribution"]);
    }

    #[test]
    fn an_attribution_object_that_was_there_before_stays_also_when_empty() {
        for (before, after) in [
            (
                "{\"attribution\": {}, \"model\": \"x\"}\n",
                serde_json::json!({}),
            ),
            (
                "{\"attribution\": {\"sessionUrl\": true}, \"model\": \"x\"}\n",
                serde_json::json!({"sessionUrl": true}),
            ),
        ] {
            let env = Env::new("attribution-users-object");
            env.write_settings(before);
            env.apply();
            env.set_target(SURFACE, false);
            env.apply();
            let installed = parse(&env.read_settings());
            assert_eq!(installed.get("attribution"), Some(&after), "{before}");
            assert_eq!(keys(&installed), ["attribution", "model"]);
        }
    }

    #[test]
    fn hidden_attribution_from_before_any_record_is_never_recorded_or_removed() {
        let env = Env::new("attribution-users-hidden");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        let text = "{\"attribution\":{\"commit\":\"\",\"pr\":\"\"},\"model\":\"x\"}\n";
        env.write_settings(text);
        env.apply();
        assert!(env.attribution_paths().is_empty());
        env.set_target(OVERRIDES_TARGET, false);
        env.apply();
        assert_eq!(parse(&env.read_settings()), parse(text));
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
    }

    #[test]
    fn a_record_from_2026_11_14_owns_both_leaves_and_moves_into_owned_values() {
        let env = Env::new("attribution-legacy");
        env.write_settings(USER_FILE);
        env.apply();
        env.make_legacy();
        assert_eq!(
            env.planned().kind,
            OperationKind::NoChange,
            "owned by its hash"
        );
        // Any apply moves the ownership into the record: the leaves, never the object.
        env.apply_rules();
        assert_eq!(env.attribution_paths(), ATTRIBUTION_LEAVES);
        assert_eq!(env.record(), Some(env.source_digest()));
        assert_eq!(env.planned().kind, OperationKind::NoChange);
    }

    #[test]
    fn an_override_only_update_carries_the_attribution_ownership_forward() {
        // A record of 2026.11.14 that owns attribution.
        let env = Env::new("attribution-carry-legacy");
        env.write_settings(USER_FILE);
        env.apply();
        env.make_legacy();
        env.set_target(OVERRIDES_TARGET, true);
        env.apply();
        assert_eq!(env.attribution_paths(), ATTRIBUTION_LEAVES);
        assert_eq!(env.owned_paths().len(), ON_REQUEST.len() + 3);
        assert_eq!(env.record(), Some(env.source_digest()));

        // A record of 2026.11.14 whose hash no longer says it owns attribution.
        drop(env);
        let env = Env::new("attribution-carry-stale");
        env.write_settings(USER_FILE);
        env.apply();
        env.make_legacy();
        env.edit_record(|record| {
            record.insert(
                "hash".into(),
                Value::String(crate::stable_digest::bytes(b"other")),
            );
        });
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.apply();
        assert!(env.attribution_paths().is_empty());
        assert_eq!(
            parse(&env.read_settings()).get("attribution"),
            Some(&hidden()),
            "not owned, not removed"
        );

        // A record of the version with the overrides alone: owned_values holds the overrides.
        drop(env);
        let env = Env::new("attribution-carry-overrides");
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        env.drop_attribution_entries();
        assert!(env.attribution_paths().is_empty());
        env.apply_rules();
        assert_eq!(env.attribution_paths(), ATTRIBUTION_LEAVES);
        assert_eq!(env.owned_paths().len(), ON_REQUEST.len() + 3);
    }

    #[test]
    fn an_update_from_2026_11_14_with_claude_config_already_off_strips_both_leaves() {
        let env = Env::new("attribution-legacy-off");
        env.write_settings(USER_FILE);
        env.apply();
        env.make_legacy();
        env.set_target(SURFACE, false);
        assert_eq!(
            env.status_detail(),
            "off · Riggverk's values are removed at the next update"
        );
        assert_eq!(env.details(), ATTRIBUTION_REMOVED);
        env.apply();
        let after = parse(&env.read_settings());
        assert_eq!(
            after.get("attribution"),
            Some(&serde_json::json!({})),
            "the object was never recorded as the app's"
        );
        for (key, value) in &parse(USER_FILE) {
            assert_eq!(after.get(key), Some(value), "{key} kept");
        }
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
    }

    #[test]
    fn ownership_that_ended_never_comes_back_from_the_hash() {
        // After a strip the user writes both values back by hand.
        let env = Env::new("attribution-one-shot-strip");
        env.write_settings(USER_FILE);
        env.apply();
        env.set_target(SURFACE, false);
        env.apply();
        env.edit_settings(|config| {
            config.insert("attribution".into(), hidden());
        });
        let text = env.read_settings();
        env.apply_rules();
        assert!(env.attribution_paths().is_empty());
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
        assert_eq!(env.read_settings(), text);

        // The user changes both values, an apply sees it, then they set both back.
        drop(env);
        let env = Env::new("attribution-one-shot-changed");
        env.write_settings(USER_FILE);
        env.apply();
        env.edit_settings(|config| {
            config.insert(
                "attribution".into(),
                serde_json::json!({"commit": "x", "pr": "y"}),
            );
        });
        env.apply_rules();
        assert_eq!(env.attribution_paths(), ["attribution"], "no leaf is owned");
        env.edit_settings(|config| {
            config.insert("attribution".into(), hidden());
        });
        let text = env.read_settings();
        // Another apply of another surface: the rules file is written anew.
        fs::remove_file(env.home.join(".claude/CLAUDE.md")).expect("rules file");
        env.apply_rules();
        assert_eq!(env.attribution_paths(), ["attribution"]);
        env.set_target(SURFACE, false);
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
        assert_eq!(env.read_settings(), text);
    }

    #[test]
    fn undo_of_an_attribution_strip_puts_the_leaves_and_the_object_back() {
        let env = Env::new("attribution-undo-strip");
        env.write_settings(USER_FILE);
        env.apply();
        let installed = env.read_settings();
        env.set_target(SURFACE, false);
        let result = env.apply();
        // An edit elsewhere in the file since stays.
        env.edit_settings(|config| {
            config.insert("theme".into(), Value::String("dark".into()));
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(restored.get("attribution"), Some(&hidden()));
        assert_eq!(restored.get("theme"), Some(&Value::String("dark".into())));
        assert_eq!(env.attribution_paths(), ALL_ATTRIBUTION);
        let mut without_theme = restored.clone();
        without_theme.shift_remove("theme");
        assert_eq!(without_theme, parse(&installed));
    }

    #[test]
    fn undo_of_an_attribution_add_takes_the_leaves_out() {
        let env = Env::new("attribution-undo-add");
        env.write_settings("{\"attribution\": {\"sessionUrl\": true}, \"model\": \"x\"}\n");
        let result = env.apply();
        env.edit_settings(|config| {
            config.insert("theme".into(), Value::String("dark".into()));
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(
            restored.get("attribution"),
            Some(&serde_json::json!({"sessionUrl": true}))
        );
        assert_eq!(keys(&restored), ["attribution", "model", "theme"]);
    }

    #[test]
    fn undo_of_an_add_from_a_manifest_without_settings_leaves_restores_as_before() {
        let env = Env::new("attribution-undo-old-manifest");
        env.write_settings(USER_FILE);
        let result = env.apply();
        let manifest = env
            .base
            .join("backups/setup")
            .join(&result.transaction_id)
            .join("manifest.json");
        let mut raw: Value = serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
        let mut found = false;
        for op in raw["operations"].as_array_mut().unwrap() {
            found |= op
                .as_object_mut()
                .unwrap()
                .remove("settings_leaves")
                .is_some();
        }
        assert!(found, "the manifest records the leaves");
        fs::write(&manifest, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();
        env.edit_settings(|config| {
            config.insert("theme".into(), Value::String("dark".into()));
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(restored.get("attribution"), None);
        assert_eq!(
            keys(&restored),
            ["env", "permissions", "hooks", "model", "theme"]
        );
    }

    #[test]
    fn undo_of_an_add_from_a_manifest_with_the_attribution_flag_alone_restores_as_before() {
        // A manifest of the version before the attribution paths: `attribution: true` only.
        let env = Env::new("attribution-undo-flag-manifest");
        env.write_settings(USER_FILE);
        let result = env.apply();
        let manifest = env
            .base
            .join("backups/setup")
            .join(&result.transaction_id)
            .join("manifest.json");
        let mut raw: Value = serde_json::from_str(&fs::read_to_string(&manifest).unwrap()).unwrap();
        let mut found = false;
        for op in raw["operations"].as_array_mut().unwrap() {
            if let Some(Value::Object(leaves)) = op.get_mut("settings_leaves") {
                leaves.insert("added".into(), serde_json::json!([]));
                leaves.remove("created_attribution");
                found = leaves.get("attribution") == Some(&Value::Bool(true));
            }
        }
        assert!(found, "the manifest records the attribution flag");
        fs::write(&manifest, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();
        env.edit_settings(|config| {
            config.insert("theme".into(), Value::String("dark".into()));
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let restored = parse(&env.read_settings());
        assert_eq!(restored.get("attribution"), None);
        assert_eq!(
            keys(&restored),
            ["env", "permissions", "hooks", "model", "theme"]
        );
    }

    #[test]
    fn undo_of_an_unrelated_apply_never_brings_back_ownership_that_ended() {
        let env = Env::new("undo-keeps-ended-ownership");
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        env.edit_settings(|config| {
            config["skillOverrides"]["retro"] = Value::String("off".into());
            config["attribution"]["commit"] = Value::String("mine".into());
        });
        // An apply of another surface sees the change: both leaves are the user's now.
        let result = env.apply_rules();
        let owned = env.owned_paths();
        assert!(
            !owned.contains(&"skillOverrides.retro".to_string()),
            "{owned:?}"
        );
        assert!(
            !owned.contains(&"attribution.commit".to_string()),
            "{owned:?}"
        );
        // The user sets both back to the app's values by hand, then undoes that apply.
        env.edit_settings(|config| {
            config["skillOverrides"]["retro"] = Value::String("name-only".into());
            config["attribution"]["commit"] = Value::String(String::new());
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        let owned = env.owned_paths();
        assert!(
            !owned.contains(&"skillOverrides.retro".to_string()),
            "{owned:?}"
        );
        assert!(
            !owned.contains(&"attribution.commit".to_string()),
            "{owned:?}"
        );
        assert_ne!(env.record(), Some(env.source_digest()));

        // Both targets off: only the leaves still the app's go.
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, false);
        env.apply();
        let after = parse(&env.read_settings());
        assert_eq!(
            after.get("skillOverrides"),
            Some(&serde_json::json!({"retro": "name-only"}))
        );
        assert_eq!(
            after.get("attribution"),
            Some(&serde_json::json!({"commit": ""}))
        );
    }

    #[test]
    fn undo_of_an_unrelated_apply_never_restores_an_older_records_ownership_that_ended() {
        let env = Env::new("undo-keeps-ended-legacy");
        env.write_settings(USER_FILE);
        env.apply();
        env.make_legacy();
        env.edit_settings(|config| {
            config.insert(
                "attribution".into(),
                serde_json::json!({"commit": "x", "pr": "y"}),
            );
        });
        let result = env.apply_rules();
        assert!(env.attribution_paths().is_empty());
        env.edit_settings(|config| {
            config.insert("attribution".into(), hidden());
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_ne!(
            env.record(),
            Some(env.source_digest()),
            "the hash no longer says the app owns them"
        );
        env.set_target(SURFACE, false);
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(plan.operations.is_empty() && !plan.has_pending_changes);
        assert_eq!(
            parse(&env.read_settings()).get("attribution"),
            Some(&hidden())
        );
    }

    #[test]
    fn undo_of_a_strip_still_brings_back_the_ownership_of_what_it_removed() {
        // The fix keeps what the undone apply itself took away.
        let env = Env::new("undo-strip-ownership");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        let owned = env.owned_paths();
        env.set_target(OVERRIDES_TARGET, false);
        let result = env.apply();
        assert!(env.owned_paths().is_empty());
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(env.owned_paths(), owned);
    }

    #[test]
    fn undo_of_a_strip_owns_again_only_the_leaves_it_put_back() {
        let env = Env::new("undo-strip-users-leaf");
        env.set_target(SURFACE, false);
        env.set_target(OVERRIDES_TARGET, true);
        env.write_settings(USER_FILE);
        env.apply();
        env.set_target(OVERRIDES_TARGET, false);
        let result = env.apply();
        // The user writes one of the entries by hand after the strip.
        env.edit_settings(|config| {
            config.insert(
                "skillOverrides".into(),
                serde_json::json!({"retro": "name-only"}),
            );
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(overrides_of(&env.read_settings()).len(), ON_REQUEST.len());
        let owned = env.owned_paths();
        assert_eq!(owned.len(), ON_REQUEST.len() - 1, "{owned:?}");
        assert!(
            !owned.contains(&"skillOverrides.retro".to_string()),
            "{owned:?}"
        );
        assert!(!owned.contains(&"skillOverrides".to_string()), "{owned:?}");
        // The next Update with the target still off takes out the managed entries and keeps the user's.
        env.apply();
        assert_eq!(
            parse(&env.read_settings()).get("skillOverrides"),
            Some(&serde_json::json!({"retro": "name-only"}))
        );
    }

    #[test]
    fn undo_of_a_strip_never_owns_an_object_the_user_added_since() {
        let env = Env::new("undo-strip-users-object");
        env.write_settings(USER_FILE);
        env.apply();
        env.set_target(SURFACE, false);
        let result = env.apply();
        env.edit_settings(|config| {
            config.insert("attribution".into(), serde_json::json!({}));
        });
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "rollback: {}", rolled.message);
        assert_eq!(
            parse(&env.read_settings()).get("attribution"),
            Some(&hidden())
        );
        assert_eq!(env.attribution_paths(), ATTRIBUTION_LEAVES);
        env.apply();
        assert_eq!(
            parse(&env.read_settings()).get("attribution"),
            Some(&serde_json::json!({})),
            "the user's object stays"
        );
    }

    #[test]
    fn an_off_surface_that_owns_only_an_object_is_not_planned_for_a_conflict() {
        let env = Env::new("retiring-object-only");
        env.write_settings(USER_FILE);
        env.apply();
        env.edit_settings(|config| {
            config.insert(
                "attribution".into(),
                serde_json::json!({"commit": "x", "pr": "y"}),
            );
        });
        env.apply_rules();
        assert_eq!(env.attribution_paths(), ["attribution"]);
        env.set_target(SURFACE, false);
        let text = env
            .read_settings()
            .replacen('{', "{\n  // SECRET-MARKER", 1);
        env.write_settings(&text);
        let plan = preview_setup(vec![SURFACE.to_string()]).unwrap();
        assert!(
            plan.operations.is_empty() && !plan.has_pending_changes,
            "{}",
            env.plan_text()
        );
    }

    #[test]
    fn undo_is_refused_whole_once_an_attribution_leaf_was_changed_since() {
        let env = Env::new("undo-refused-attribution-edit");
        env.write_settings(USER_FILE);
        let result = env.apply();
        env.edit_settings(|config| {
            config["attribution"]["commit"] = Value::String("mine".into());
            config.insert("theme".into(), Value::String("dark".into()));
        });
        let edited = env.read_settings();
        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(!rolled.success, "{}", rolled.message);
        assert_eq!(
            env.read_settings(),
            edited,
            "the file is left as the user has it"
        );
    }
}
