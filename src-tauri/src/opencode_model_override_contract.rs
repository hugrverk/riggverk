use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

fn temp_root(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("riggverk-model-override-{name}-{nonce}"))
}

fn write_file(root: &Path, rel: &str, content: &str) -> PathBuf {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(&path, content).expect("write file");
    path
}

fn with_isolated_home<T>(name: &str, run: impl FnOnce(&Path) -> T) -> T {
    let _guard = crate::test_env::guard::lock();
    let _env = crate::test_env::guard::EnvRestore::capture();
    let home = temp_root(name);
    fs::create_dir_all(&home).expect("create home");
    crate::test_env::set_test_user_dirs(&home);

    let result = run(&home);

    let _ = fs::remove_dir_all(&home);
    result
}

#[test]
fn update_model_selection_writes_override_without_touching_workspace_templates() {
    with_isolated_home("write", |_home| {
        let workspace = temp_root("workspace");
        let base = write_file(
            &workspace,
            "templates/opencode.base.json",
            r#"{"model":"old/model","small_model":"old/small"}"#,
        );
        let snapshot = write_file(
            &workspace,
            "templates/opencode.json",
            r#"{"model":"old/model","small_model":"old/small"}"#,
        );
        let base_before = fs::read_to_string(&base).expect("read base before");
        let snapshot_before = fs::read_to_string(&snapshot).expect("read snapshot before");

        let message = crate::commands::update_opencode_model_selection(
            "new-provider/new-model".to_string(),
            "new-provider/new-small".to_string(),
            None,
            None,
        )
        .expect("save override");
        assert!(message.contains("Run Install/Update"));

        assert_eq!(
            fs::read_to_string(&base).expect("read base after"),
            base_before,
            "model selection must not mutate opencode.base.json",
        );
        assert_eq!(
            fs::read_to_string(&snapshot).expect("read snapshot after"),
            snapshot_before,
            "model selection must not mutate opencode.json",
        );

        let selection = crate::commands::read_opencode_model_selection().expect("read override");
        assert_eq!(selection.model, "new-provider/new-model");
        assert_eq!(selection.small_model, "new-provider/new-small");

        let _ = fs::remove_dir_all(&workspace);
    });
}

#[test]
fn render_expected_opencode_config_applies_saved_model_override() {
    with_isolated_home("render", |home| {
        crate::commands::update_opencode_model_selection(
            "override-provider/large".to_string(),
            "override-provider/small".to_string(),
            None,
            None,
        )
        .expect("save override");

        let template = serde_json::json!({
            "model": "template-provider/large",
            "small_model": "template-provider/small",
            "mcp": {
                "playwright": {
                    "environment": {
                        "PLAYWRIGHT_BROWSERS_PATH": "__PLAYWRIGHT_BROWSERS_PATH__"
                    }
                }
            }
        });
        let rendered = crate::commands::render_expected_opencode_config(&template, home)
            .expect("render expected config");

        assert_eq!(
            rendered.get("model").and_then(|v| v.as_str()),
            Some("override-provider/large"),
        );
        assert_eq!(
            rendered.get("small_model").and_then(|v| v.as_str()),
            Some("override-provider/small"),
        );
    });
}

fn stored_override_path() -> PathBuf {
    crate::platform_paths::app_support_dir(
        &crate::platform_paths::PlatformEnv::from_process_env(),
        crate::platform_paths::Platform::current(),
    )
    .expect("app support dir")
    .join("opencode-model-selection.json")
}

#[test]
fn update_model_selection_accepts_nested_ids_and_persists_trimmed_values() {
    with_isolated_home("nested", |_home| {
        let message = crate::commands::update_opencode_model_selection(
            "  lmstudio/google/gemma-3n-e4b \n".to_string(),
            " opencode-go/deepseek-v4-flash ".to_string(),
            None,
            None,
        )
        .expect("nested provider/org/model ids are valid");
        assert!(message.contains("model=lmstudio/google/gemma-3n-e4b,"));

        let selection = crate::commands::read_opencode_model_selection().expect("read override");
        assert_eq!(selection.model, "lmstudio/google/gemma-3n-e4b");
        assert_eq!(selection.small_model, "opencode-go/deepseek-v4-flash");

        let stored: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(stored_override_path()).expect("read stored override"),
        )
        .expect("parse stored override");
        assert_eq!(stored["model"], "lmstudio/google/gemma-3n-e4b");
        assert_eq!(stored["small_model"], "opencode-go/deepseek-v4-flash");

        // Repeated saves use no fixed temp name and leave no temp file behind.
        crate::commands::update_opencode_model_selection(
            "a/b".to_string(),
            "c/d".to_string(),
            None,
            None,
        )
        .expect("second save");
        let leftovers: Vec<_> = fs::read_dir(stored_override_path().parent().expect("parent"))
            .expect("list app support dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temp files left behind: {leftovers:?}"
        );
    });
}

#[test]
fn update_model_selection_rejects_malformed_ids_without_touching_saved_override() {
    with_isolated_home("reject", |_home| {
        crate::commands::update_opencode_model_selection(
            "good/model".to_string(),
            "good/small".to_string(),
            None,
            None,
        )
        .expect("seed override");
        let path = stored_override_path();
        let before = fs::read(&path).expect("read seeded override");

        for (model, small_model) in [
            ("provider//model", "good/small"),
            ("good/model", "good/small/"),
            ("good/mod el", "good/small"),
            ("good/model", "good/sm\nall"),
            ("justmodel", "good/small"),
        ] {
            assert!(
                crate::commands::update_opencode_model_selection(
                    model.to_string(),
                    small_model.to_string(),
                    None,
                    None,
                )
                .is_err(),
                "must reject {model:?} / {small_model:?}",
            );
        }
        assert_eq!(fs::read(&path).expect("read override after"), before);
    });
}

const ROLES: [&str; 5] = ["repo-scout", "inspector", "sentinel", "verifier", "scribe"];

fn read_stored_override() -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(stored_override_path()).expect("read stored override"))
        .expect("parse stored override")
}

/// The `model`, `small_model` and subagent sources of a selection, as the pane receives them.
fn sources(selection: &impl serde::Serialize) -> Vec<String> {
    let json = serde_json::to_value(selection).expect("serialize selection");
    ["model_source", "small_model_source", "subagent_source"]
        .iter()
        .map(|key| json[key].as_str().expect("source is a string").to_string())
        .collect()
}

/// The bundled `model` and `small_model` of an isolated home (no override, no workspace).
fn bundled_defaults() -> (String, String) {
    let selection = crate::commands::read_opencode_model_selection().expect("read defaults");
    (selection.model, selection.small_model)
}

fn stored_keys() -> Vec<String> {
    let mut keys: Vec<String> = read_stored_override()
        .as_object()
        .expect("stored override is an object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

#[test]
fn saving_only_a_subagent_model_leaves_the_main_models_following_the_bundled_default() {
    with_isolated_home("subagent-only", |home| {
        let (default_model, default_small) = bundled_defaults();

        // The pane sends all three values; the two the user did not change equal the defaults.
        crate::commands::update_opencode_model_selection(
            default_model.clone(),
            default_small.clone(),
            Some("cheap/fast".to_string()),
            None,
        )
        .expect("save a subagent model only");

        assert_eq!(stored_keys(), ["schema_version", "subagent_model"]);
        let selection = crate::commands::read_opencode_model_selection().expect("read");
        assert_eq!(selection.model, default_model);
        assert_eq!(selection.small_model, default_small);
        assert_eq!(selection.subagent_model, "cheap/fast");
        assert_eq!(
            sources(&selection),
            ["bundled default", "bundled default", "override"]
        );

        // The bundled default moves on: the next install reaches the user, the subagent model stays.
        let template =
            |model: &str, small: &str| serde_json::json!({"model": model, "small_model": small});
        let install = |installed: &serde_json::Value, template: &serde_json::Value| {
            let rendered = crate::commands::render_expected_opencode_config(template, home)
                .expect("render expected config");
            crate::commands::merge_managed_opencode_config(
                installed,
                &crate::commands::extract_managed_opencode_config(&rendered),
            )
        };
        let first = install(
            &serde_json::json!({}),
            &template("bundled/large-1", "bundled/small-1"),
        );
        assert_eq!(first["model"], "bundled/large-1");
        let later = install(&first, &template("bundled/large-2", "bundled/small-2"));
        assert_eq!(later["model"], "bundled/large-2");
        assert_eq!(later["small_model"], "bundled/small-2");
        for role in ROLES {
            assert_eq!(later["agent"][role]["model"], "cheap/fast", "{role}");
        }
    });
}

#[test]
fn values_equal_to_the_bundled_default_are_not_stored() {
    with_isolated_home("equal-default", |_home| {
        let (default_model, default_small) = bundled_defaults();

        crate::commands::update_opencode_model_selection(
            default_model.clone(),
            "mine/small".to_string(),
            None,
            None,
        )
        .expect("save a small model only");
        assert_eq!(stored_keys(), ["schema_version", "small_model"]);
        let selection = crate::commands::read_opencode_model_selection().expect("read");
        assert_eq!(
            sources(&selection),
            ["bundled default", "override", "bundled default"]
        );

        // Changing the model too stores it; setting it back to the default drops it again.
        crate::commands::update_opencode_model_selection(
            "mine/large".to_string(),
            "mine/small".to_string(),
            None,
            None,
        )
        .expect("save both");
        assert_eq!(stored_keys(), ["model", "schema_version", "small_model"]);
        crate::commands::update_opencode_model_selection(
            default_model.clone(),
            "mine/small".to_string(),
            None,
            None,
        )
        .expect("save the default model again");
        assert_eq!(stored_keys(), ["schema_version", "small_model"]);

        // Nothing left to override: the file is deleted, not written empty.
        let message = crate::commands::update_opencode_model_selection(
            default_model,
            default_small,
            None,
            None,
        )
        .expect("save only defaults");
        assert!(message.contains("not stored"), "{message}");
        assert!(
            !stored_override_path().exists(),
            "{:?}",
            stored_override_path()
        );
        let selection = crate::commands::read_opencode_model_selection().expect("read");
        assert_eq!(sources(&selection), ["bundled default"; 3]);

        // Saving defaults when there is no file is fine too.
        let (model, small) = bundled_defaults();
        crate::commands::update_opencode_model_selection(model, small, None, None)
            .expect("save defaults without an override");
        assert!(!stored_override_path().exists());
    });
}

#[test]
fn an_old_file_with_both_main_models_still_applies_both_as_explicit_overrides() {
    with_isolated_home("old-file", |home| {
        let default_model = "opencode-go/glm-5.2".to_string();
        let path = stored_override_path();
        fs::create_dir_all(path.parent().expect("parent")).expect("create app support dir");
        // What every earlier app version wrote: both models, no subagent model. The first equals
        // the bundled default, which an old file keeps as an explicit override.
        fs::write(
            &path,
            format!(
                r#"{{"schema_version":1,"model":"{default_model}","small_model":"old/small"}}"#
            ),
        )
        .expect("write old override");

        let selection = crate::commands::read_opencode_model_selection().expect("read");
        assert_eq!(selection.model, default_model);
        assert_eq!(selection.small_model, "old/small");
        assert_eq!(
            sources(&selection),
            ["override", "override", "bundled default"]
        );

        let template = serde_json::json!({"model": "tpl/large", "small_model": "tpl/small"});
        let rendered = crate::commands::render_expected_opencode_config(&template, home)
            .expect("render expected config");
        assert_eq!(rendered["model"], default_model.as_str());
        assert_eq!(rendered["small_model"], "old/small");
        assert!(rendered.get("agent").is_none());

        // A pane save that only adds a subagent model keeps the explicit small model. The model
        // equals the bundled default, so it is stored as absent from now on and follows it.
        crate::commands::update_opencode_model_selection(
            selection.model.clone(),
            selection.small_model.clone(),
            Some("cheap/fast".to_string()),
            None,
        )
        .expect("save with a subagent model");
        assert_eq!(
            stored_keys(),
            ["model", "schema_version", "small_model", "subagent_model"]
        );
        assert_eq!(read_stored_override()["small_model"], "old/small");
    });
}

#[test]
fn subagent_model_is_stored_with_the_override_and_cleared_by_saving_without_it() {
    with_isolated_home("subagent-store", |_home| {
        let message = crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            "main/small".to_string(),
            Some("  cheap/fast ".to_string()),
            None,
        )
        .expect("save override with a subagent model");
        assert!(message.contains("subagent_model=cheap/fast"), "{message}");

        let selection = crate::commands::read_opencode_model_selection().expect("read override");
        assert_eq!(selection.subagent_model, "cheap/fast");
        assert_eq!(sources(&selection), ["override", "override", "override"]);
        assert_eq!(read_stored_override()["subagent_model"], "cheap/fast");

        // An empty value means "inherit the main model": the key is not stored at all.
        for unset in [None, Some("   ".to_string())] {
            crate::commands::update_opencode_model_selection(
                "main/large".to_string(),
                "main/small".to_string(),
                unset,
                None,
            )
            .expect("save override without a subagent model");
            let selection =
                crate::commands::read_opencode_model_selection().expect("read override");
            assert_eq!(selection.subagent_model, "");
            assert_eq!(
                sources(&selection),
                ["override", "override", "bundled default"]
            );
            assert!(read_stored_override().get("subagent_model").is_none());
        }
    });
}

#[test]
fn a_malformed_subagent_model_is_rejected_without_touching_the_saved_override() {
    with_isolated_home("subagent-reject", |_home| {
        crate::commands::update_opencode_model_selection(
            "good/model".to_string(),
            "good/small".to_string(),
            Some("good/subagent".to_string()),
            None,
        )
        .expect("seed override");
        let before = fs::read(stored_override_path()).expect("read seeded override");

        for bad in ["nope", "bad//model", "bad/mod el", "bad/model/"] {
            assert!(
                crate::commands::update_opencode_model_selection(
                    "good/model".to_string(),
                    "good/small".to_string(),
                    Some(bad.to_string()),
                    None,
                )
                .is_err(),
                "must reject {bad:?}",
            );
        }
        assert_eq!(
            fs::read(stored_override_path()).expect("read after"),
            before
        );
    });
}

#[test]
fn critic_model_is_an_independent_optional_override_with_no_bundled_default() {
    with_isolated_home("critic-store", |_home| {
        let (model, small) = bundled_defaults();
        for critic in ["  local/org/strong \n", "other/model"] {
            let message = crate::commands::update_opencode_model_selection(
                model.clone(),
                small.clone(),
                None,
                Some(critic.to_string()),
            )
            .expect("save critic only");
            assert!(message.contains(&format!("critic_model={}", critic.trim())));
            assert_eq!(stored_keys(), ["critic_model", "schema_version"]);
            let selection = crate::commands::read_opencode_model_selection().expect("read");
            assert_eq!(selection.critic_model, critic.trim());
            assert_eq!(selection.critic_source, "override");
            assert_eq!(selection.model, model);
            assert_eq!(selection.small_model, small);
            assert_eq!(selection.subagent_model, "");
            assert_eq!(sources(&selection), ["bundled default"; 3]);
        }

        let before = fs::read(stored_override_path()).expect("read seeded override");
        for bad in [
            "nope",
            "bad//model",
            "bad/mod el",
            "bad/model/",
            "bad/mo\tdel",
        ] {
            assert!(crate::commands::update_opencode_model_selection(
                model.clone(),
                small.clone(),
                None,
                Some(bad.to_string()),
            )
            .is_err());
            assert_eq!(fs::read(stored_override_path()).expect("unchanged"), before);
        }

        for unset in [None, Some("   ".to_string())] {
            crate::commands::update_opencode_model_selection(
                model.clone(),
                small.clone(),
                None,
                Some("strong/critic".to_string()),
            )
            .expect("seed critic");
            crate::commands::update_opencode_model_selection(
                model.clone(),
                small.clone(),
                None,
                unset,
            )
            .expect("clear critic");
            assert!(!stored_override_path().exists());
            let selection = crate::commands::read_opencode_model_selection().expect("read");
            assert_eq!(selection.critic_model, "");
            assert_eq!(selection.critic_source, "bundled default");
        }
    });
}

#[test]
fn critic_precedence_clearing_and_repeated_merges_preserve_user_keys_and_order() {
    with_isolated_home("critic-install", |home| {
        let (model, small) = bundled_defaults();
        let template = serde_json::json!({"model": model, "small_model": small});
        let install = |installed: &serde_json::Value| {
            let expected =
                crate::commands::render_expected_opencode_config(&template, home).expect("render");
            let merged = crate::commands::merge_managed_opencode_config(
                installed,
                &crate::commands::extract_managed_opencode_config(&expected),
            );
            assert!(crate::commands::managed_opencode_keys_match(
                &merged, &expected
            ));
            merged
        };
        let mut installed = serde_json::json!({
            "provider": {"mine": {}},
            "agent": {
                "inspector": {"description": "mine", "model": "old/model", "temperature": 0.1},
                "custom": {"model": "mine/custom"},
                "architect": {"model": "mine/main"},
            },
        });
        for subagent in [Some("cheap/fast"), None] {
            crate::commands::update_opencode_model_selection(
                model.clone(),
                small.clone(),
                subagent.map(str::to_string),
                Some("strong/critic".to_string()),
            )
            .expect("save critic");
            let pinned = install(&installed);
            assert_eq!(pinned["agent"]["inspector"]["model"], "strong/critic");
            for role in ["repo-scout", "sentinel", "verifier", "scribe"] {
                assert_eq!(
                    pinned["agent"][role].get("model").and_then(|v| v.as_str()),
                    subagent
                );
            }
            assert_eq!(
                pinned["agent"]["inspector"]
                    .as_object()
                    .unwrap()
                    .keys()
                    .map(String::as_str)
                    .collect::<Vec<_>>(),
                ["description", "model", "temperature"]
            );
            assert_eq!(pinned["agent"]["custom"], installed["agent"]["custom"]);
            assert_eq!(
                pinned["agent"]["architect"],
                installed["agent"]["architect"]
            );
            assert_eq!(pinned["provider"], installed["provider"]);
            assert_eq!(
                install(&pinned).to_string(),
                pinned.to_string(),
                "converges with critic"
            );

            crate::commands::update_opencode_model_selection(
                model.clone(),
                small.clone(),
                subagent.map(str::to_string),
                None,
            )
            .expect("clear only critic");
            let cleared = install(&pinned);
            assert_eq!(
                cleared["agent"]["inspector"]
                    .get("model")
                    .and_then(|v| v.as_str()),
                subagent
            );
            assert_eq!(cleared["agent"]["inspector"]["description"], "mine");
            assert_eq!(cleared["agent"]["inspector"]["temperature"], 0.1);
            assert_eq!(
                install(&cleared).to_string(),
                cleared.to_string(),
                "converges after clearing"
            );
            installed = cleared;
        }

        // An inspector entry containing only the managed model disappears entirely on reset.
        crate::commands::update_opencode_model_selection(
            model,
            small,
            None,
            Some("strong/critic".to_string()),
        )
        .expect("save critic only");
        let pinned = install(&serde_json::json!({}));
        crate::commands::reset_opencode_model_selection().expect("reset critic");
        assert!(install(&pinned).get("agent").is_none());
    });
}

#[test]
fn install_merge_pins_exactly_the_five_roles_keeps_user_agent_keys_and_clearing_removes_them() {
    with_isolated_home("subagent-install", |home| {
        let template = serde_json::json!({
            "model": "template/large",
            "small_model": "template/small",
            "agent": {"plan": {"permission": {"edit": {"*": "deny"}}}},
        });
        let installed = serde_json::json!({
            "agent": {
                "repo-scout": {"description": "my scout", "model": "mine/old"},
                "architect": {"model": "mine/architect"},
                "custom": {"model": "mine/custom"},
            },
            "provider": {"mine": {}},
        });
        let install = |installed: &serde_json::Value| {
            let rendered = crate::commands::render_expected_opencode_config(&template, home)
                .expect("render expected config");
            crate::commands::merge_managed_opencode_config(
                installed,
                &crate::commands::extract_managed_opencode_config(&rendered),
            )
        };

        crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            "main/small".to_string(),
            Some("cheap/fast".to_string()),
            None,
        )
        .expect("save override");
        let pinned = install(&installed);
        for role in ROLES {
            assert_eq!(pinned["agent"][role]["model"], "cheap/fast", "{role}");
        }
        let mut agents: Vec<&str> = pinned["agent"]
            .as_object()
            .expect("agent block")
            .keys()
            .map(String::as_str)
            .collect();
        agents.sort_unstable();
        assert_eq!(
            agents,
            [
                "architect",
                "custom",
                "inspector",
                "plan",
                "repo-scout",
                "scribe",
                "sentinel",
                "verifier"
            ]
        );
        assert_eq!(pinned["agent"]["repo-scout"]["description"], "my scout");
        assert_eq!(
            pinned["agent"]["architect"],
            installed["agent"]["architect"]
        );
        assert_eq!(pinned["agent"]["custom"], installed["agent"]["custom"]);
        assert_eq!(pinned["provider"], installed["provider"]);
        assert_eq!(pinned["model"], "main/large");

        // Reset, then install again: the managed entries go, the user's keys stay.
        crate::commands::reset_opencode_model_selection().expect("reset override");
        let cleared = install(&pinned);
        assert_eq!(cleared["model"], "template/large");
        assert_eq!(
            cleared["agent"]["repo-scout"],
            serde_json::json!({"description": "my scout"})
        );
        assert_eq!(
            cleared["agent"]["architect"],
            installed["agent"]["architect"]
        );
        assert_eq!(cleared["agent"]["custom"], installed["agent"]["custom"]);
        for role in ["inspector", "sentinel", "verifier", "scribe"] {
            assert!(cleared["agent"].get(role).is_none(), "{role}");
        }
        assert_eq!(cleared["agent"]["plan"], template["agent"]["plan"]);
    });
}

#[test]
fn reset_deletes_the_override_and_returns_to_the_bundled_default() {
    with_isolated_home("reset", |_home| {
        crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            "main/small".to_string(),
            Some("cheap/fast".to_string()),
            None,
        )
        .expect("save override");
        assert!(stored_override_path().is_file());

        let message = crate::commands::reset_opencode_model_selection().expect("reset");
        assert!(message.contains("removed"), "{message}");
        assert!(!stored_override_path().exists(), "the file is gone");
        let leftovers: Vec<_> = fs::read_dir(stored_override_path().parent().expect("parent"))
            .expect("list app support dir")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("opencode-model-selection"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");

        let selection = crate::commands::read_opencode_model_selection().expect("read");
        assert_ne!(selection.model, "main/large");
        assert_eq!(selection.subagent_model, "");
        assert_eq!(sources(&selection), ["bundled default"; 3]);

        // Resetting what is not there is not an error.
        assert!(crate::commands::reset_opencode_model_selection().is_ok());
    });
}

#[test]
fn reset_removes_an_override_file_that_no_longer_parses() {
    with_isolated_home("reset-corrupt", |_home| {
        let path = stored_override_path();
        fs::create_dir_all(path.parent().expect("parent")).expect("create app support dir");
        fs::write(&path, "{not json").expect("write corrupt override");
        let selection = crate::commands::read_opencode_model_selection().expect("read");
        assert_eq!(sources(&selection), ["bundled default"; 3]);

        crate::commands::reset_opencode_model_selection().expect("reset");
        assert!(!path.exists());
    });
}

/// Points Install at an isolated workspace and backup folder under `home` and seeds the
/// installed `opencode.json` with `installed`. Returns the config path.
fn seed_real_config(home: &Path, installed: &serde_json::Value) -> PathBuf {
    unsafe {
        std::env::set_var("RIGGVERK_WORKSPACE_PATH", home.join("workspace"));
        std::env::set_var("RIGGVERK_BACKUP_DIR", home.join("backups"));
    }
    let home = crate::agent_targets::home_dir().expect("resolved home");
    let config_path = home.join(".config/opencode/opencode.json");
    fs::create_dir_all(config_path.parent().expect("parent")).expect("config dir");
    write_config(&config_path, installed);
    config_path
}

fn write_config(path: &Path, config: &serde_json::Value) {
    fs::write(path, config.to_string()).expect("write installed config");
}

fn read_config(path: &Path) -> serde_json::Value {
    serde_json::from_str(&fs::read_to_string(path).expect("read installed config"))
        .expect("parse installed config")
}

fn preview_config() -> crate::setup_lifecycle::SetupPlan {
    crate::commands::preview_setup(vec!["open_code_config".into()]).expect("preview")
}

/// The plan for the OpenCode config holds no conflict and no pending change.
fn assert_config_synced() {
    let plan = preview_config();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    assert!(
        plan.synced
            .contains(&crate::setup_lifecycle::SetupSurfaceId::OpenCodeConfig),
        "{}",
        plan.summary
    );
}

/// A real Install of the OpenCode config, through preview and apply.
fn install_config(config_path: &Path) -> serde_json::Value {
    install_config_transaction();
    read_config(config_path)
}

/// [`install_config`], returning the id of its transaction.
fn install_config_transaction() -> String {
    let plan = preview_config();
    assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    let result = crate::commands::apply_setup(
        vec!["open_code_config".into()],
        true,
        plan.plan_fingerprint.clone(),
        plan.preview_token.clone(),
    )
    .expect("apply");
    assert!(result.success, "{}", result.message);
    result.transaction_id
}

#[test]
fn unowned_global_models_keep_their_bytes_and_never_cause_drift() {
    with_isolated_home("global-user-model", |home| {
        let path = seed_real_config(home, &serde_json::json!({}));
        // Escapes are semantically ordinary characters but must survive an unrelated update.
        let original = r#"{"model":"opencode-go/\u0067lm-5.2","small_model":"custom/\u006dain"}"#;
        fs::write(&path, original).unwrap();
        let first = install_config(&path);
        assert_eq!(first["model"], "opencode-go/glm-5.2");
        let bytes = fs::read_to_string(&path).unwrap();
        assert!(bytes.contains(r#""opencode-go/\u0067lm-5.2""#));
        assert!(bytes.contains(r#""custom/\u006dain""#));
        assert_config_synced();
        let before = fs::read(&path).unwrap();
        assert_config_synced();
        assert_eq!(fs::read(&path).unwrap(), before);

        // Explicit role overrides still install without changing either global model token.
        crate::commands::update_opencode_model_selection(
            String::new(),
            String::new(),
            Some("role/model".into()),
            None,
        )
        .unwrap();
        let updated = install_config(&path);
        assert_eq!(updated["agent"]["inspector"]["model"], "role/model");
        let bytes = fs::read_to_string(&path).unwrap();
        assert!(bytes.contains(r#""opencode-go/\u0067lm-5.2""#));
        assert!(bytes.contains(r#""custom/\u006dain""#));
        assert_config_synced();
    });
}

#[test]
fn fresh_opencode_config_does_not_seed_global_models() {
    with_isolated_home("global-fresh", |home| {
        let path = seed_real_config(home, &serde_json::json!({}));
        let config = install_config(&path);
        assert!(config.get("model").is_none());
        assert!(config.get("small_model").is_none());
        assert_config_synced();
    });
}

#[test]
fn a_real_install_pins_the_roles_and_the_next_one_removes_them_after_a_reset() {
    with_isolated_home("apply", |home| {
        let user_agent_keys = serde_json::json!({
            "repo-scout": {"description": "my scout"},
            "custom": {"model": "mine/custom"},
        });
        let config_path = seed_real_config(
            home,
            &serde_json::json!({"agent": user_agent_keys, "provider": {"mine": {}}}),
        );
        let install = || install_config(&config_path);

        crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            "main/small".to_string(),
            Some("cheap/fast".to_string()),
            Some("strong/critic".to_string()),
        )
        .expect("save override");
        let pinned = install();
        assert_eq!(pinned["model"], "main/large");
        for role in ROLES {
            let expected = if role == "inspector" {
                "strong/critic"
            } else {
                "cheap/fast"
            };
            assert_eq!(pinned["agent"][role]["model"], expected, "{role}");
        }
        assert!(pinned["agent"].get("architect").is_none());
        assert_eq!(pinned["agent"]["repo-scout"]["description"], "my scout");
        assert_eq!(pinned["agent"]["custom"], user_agent_keys["custom"]);
        assert_eq!(pinned["provider"], serde_json::json!({"mine": {}}));

        crate::commands::reset_opencode_model_selection().expect("reset");
        let cleared = install();
        assert_eq!(cleared["model"], "main/large");
        assert!(!cleared.to_string().contains("cheap/fast"), "{cleared}");
        assert!(!cleared.to_string().contains("strong/critic"), "{cleared}");
        assert_eq!(
            cleared["agent"]["repo-scout"],
            serde_json::json!({"description": "my scout"})
        );
        assert_eq!(cleared["agent"]["custom"], user_agent_keys["custom"]);
        for role in ["inspector", "sentinel", "verifier", "scribe"] {
            assert!(cleared["agent"].get(role).is_none(), "{role}");
        }
        assert_eq!(cleared["provider"], serde_json::json!({"mine": {}}));
    });
}

#[test]
fn a_user_role_model_without_an_override_survives_install_and_is_never_a_conflict() {
    with_isolated_home("user-pin", |home| {
        let config_path = seed_real_config(
            home,
            &serde_json::json!({
                "agent": {
                    "inspector": {"model": "mine/pin"},
                    "sentinel": {"description": "mine", "model": "mine/sentinel"},
                },
                "provider": {"mine": {}},
            }),
        );

        let first = install_config(&config_path);
        assert_eq!(first["agent"]["inspector"]["model"], "mine/pin");
        assert_eq!(first["agent"]["sentinel"]["model"], "mine/sentinel");
        assert_eq!(first["agent"]["sentinel"]["description"], "mine");
        assert_config_synced();

        // The user changes and adds pins after the install: still theirs, still no conflict.
        let mut edited = first.clone();
        edited["agent"]["inspector"]["model"] = serde_json::json!("mine/other");
        edited["agent"]["verifier"] = serde_json::json!({"model": "mine/verifier"});
        write_config(&config_path, &edited);
        assert_config_synced();

        // A managed change elsewhere is applied without touching the pins.
        crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            bundled_defaults().1,
            None,
            None,
        )
        .expect("save a main model override");
        let updated = install_config(&config_path);
        assert_eq!(updated["model"], "main/large");
        assert_eq!(updated["agent"]["inspector"]["model"], "mine/other");
        assert_eq!(updated["agent"]["sentinel"]["model"], "mine/sentinel");
        assert_eq!(updated["agent"]["verifier"]["model"], "mine/verifier");
        assert_config_synced();
    });
}

#[test]
fn an_app_pin_the_user_changes_after_clearing_the_override_stays_theirs() {
    with_isolated_home("edited-pin", |home| {
        let config_path = seed_real_config(home, &serde_json::json!({"provider": {"mine": {}}}));
        crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            "main/small".to_string(),
            Some("cheap/fast".to_string()),
            None,
        )
        .expect("save override");
        let pinned = install_config(&config_path);
        for role in ROLES {
            assert_eq!(pinned["agent"][role]["model"], "cheap/fast", "{role}");
        }

        crate::commands::reset_opencode_model_selection().expect("reset");
        let mut edited = pinned.clone();
        edited["agent"]["inspector"]["model"] = serde_json::json!("mine/own");
        write_config(&config_path, &edited);

        let cleared = install_config(&config_path);
        assert_eq!(cleared["agent"]["inspector"]["model"], "mine/own");
        for role in ["repo-scout", "sentinel", "verifier", "scribe"] {
            assert!(cleared["agent"].get(role).is_none(), "{role}: {cleared}");
        }
        assert_eq!(cleared["provider"], serde_json::json!({"mine": {}}));
        assert_config_synced();

        // The value the app wrote once is no longer its own: typing it back keeps it too.
        let mut retyped = cleared.clone();
        retyped["agent"]["scribe"] = serde_json::json!({"model": "cheap/fast"});
        write_config(&config_path, &retyped);
        assert_config_synced();
    });
}

#[test]
fn pins_from_a_record_without_role_models_stay_after_a_reset_and_are_no_conflict() {
    with_isolated_home("legacy-record", |home| {
        let config_path = seed_real_config(home, &serde_json::json!({}));
        crate::commands::update_opencode_model_selection(
            "main/large".to_string(),
            "main/small".to_string(),
            Some("cheap/fast".to_string()),
            None,
        )
        .expect("save override");
        install_config(&config_path);

        // A record as an older version kept it: no role models, so nothing is proven.
        let workspace = home.join("workspace");
        let mut state = crate::managed_state::read_managed_state(&workspace).expect("record");
        for record in &mut state.artifacts {
            record.role_models.clear();
        }
        crate::managed_state::write_managed_state_atomic(&workspace, &state).expect("write");

        // The reset leaves both globals and unproven pins untouched, with no update.
        crate::commands::reset_opencode_model_selection().expect("reset");
        assert_config_synced();
        let updated = read_config(&config_path);
        assert_eq!(updated["model"], "main/large");
        for role in ROLES {
            assert_eq!(updated["agent"][role]["model"], "cheap/fast", "{role}");
        }
        assert_config_synced();
    });
}

/// Installs the OpenCode config over a file with a user `provider` block, then makes a second
/// write (a role-model override). Returns the config path, the file as the first install left
/// it, and the id of the second transaction, the one the tests undo.
fn install_then_override(home: &Path) -> (PathBuf, String, String) {
    let config_path = seed_real_config(
        home,
        &serde_json::json!({"provider": {"first": {}, "second": {}}}),
    );
    install_config(&config_path);
    let first = fs::read_to_string(&config_path).expect("read installed config");
    crate::commands::update_opencode_model_selection(
        String::new(),
        String::new(),
        Some("role/model".into()),
        None,
    )
    .expect("save override");
    let second = install_config_transaction();
    assert_eq!(
        read_config(&config_path)["agent"]["inspector"]["model"],
        "role/model"
    );
    (config_path, first, second)
}

/// The object at `pointer` with its keys in reverse order.
fn reverse_keys(config: &mut serde_json::Value, pointer: &str) {
    let value = config.pointer_mut(pointer).expect("object to reorder");
    let reversed: serde_json::Map<String, serde_json::Value> = value
        .as_object()
        .expect("an object")
        .iter()
        .rev()
        .map(|(key, child)| (key.clone(), child.clone()))
        .collect();
    assert!(reversed.len() > 1, "{pointer} has one key");
    *value = serde_json::Value::Object(reversed);
}

fn edit_config(path: &Path, edit: impl FnOnce(&mut serde_json::Value)) {
    let mut config = read_config(path);
    edit(&mut config);
    write_config(path, &config);
}

fn managed_state(home: &Path) -> Option<crate::managed_state::ManagedState> {
    crate::managed_state::read_managed_state(&home.join("workspace"))
}

fn undo(transaction_id: &str) -> crate::commands::setup::SetupResult {
    crate::commands::setup::rollback_setup_transaction(transaction_id.to_string(), false)
        .expect("rollback")
}

/// The managed keys of `config`, serialized in the order the file holds them.
fn ordered_managed(config: &serde_json::Value) -> String {
    serde_json::to_string(&crate::commands::extract_managed_opencode_config(config)).unwrap()
}

/// The Undo refuses: the file and the managed state stay exactly as they are.
fn assert_undo_refused(home: &Path, config_path: &Path, transaction_id: &str) {
    let bytes = fs::read(config_path).expect("read config");
    let state = managed_state(home);
    let result = undo(transaction_id);
    assert!(!result.success, "{}", result.message);
    assert_eq!(
        result.message,
        "Rollback preflight failed: artifact changed since apply: artifact changed since apply"
    );
    // Compared without printing the file.
    assert!(
        fs::read(config_path).expect("read config") == bytes,
        "the file is unchanged"
    );
    assert_eq!(managed_state(home), state);
}

/// The Undo restores the managed keys as the first install left them, in their order.
fn assert_undo_restored(
    config_path: &Path,
    first: &str,
    transaction_id: &str,
) -> serde_json::Value {
    let result = undo(transaction_id);
    assert!(result.success, "{}", result.message);
    let restored = read_config(config_path);
    let first: serde_json::Value = serde_json::from_str(first).expect("first install");
    assert_eq!(ordered_managed(&restored), ordered_managed(&first));
    restored
}

#[test]
fn undo_refuses_a_permission_block_whose_rules_were_reordered() {
    with_isolated_home("undo-permission-order", |home| {
        let (config_path, _, transaction) = install_then_override(home);
        edit_config(&config_path, |config| reverse_keys(config, "/permission"));
        assert_undo_refused(home, &config_path, &transaction);
    });
}

#[test]
fn undo_refuses_a_reordered_object_inside_the_permission_block() {
    with_isolated_home("undo-nested-order", |home| {
        let (config_path, _, transaction) = install_then_override(home);
        edit_config(&config_path, |config| {
            reverse_keys(config, "/permission/bash")
        });
        assert_undo_refused(home, &config_path, &transaction);
    });
}

#[test]
fn undo_refuses_a_reordered_plan_agent_permission_block() {
    with_isolated_home("undo-plan-order", |home| {
        let (config_path, _, transaction) = install_then_override(home);
        edit_config(&config_path, |config| {
            reverse_keys(config, "/agent/plan/permission")
        });
        assert_undo_refused(home, &config_path, &transaction);
    });
}

#[test]
fn undo_still_restores_beside_an_edit_of_an_unmanaged_key() {
    with_isolated_home("undo-unmanaged-edit", |home| {
        let (config_path, first, transaction) = install_then_override(home);
        edit_config(&config_path, |config| {
            config["provider"]["third"] = serde_json::json!({});
        });
        let restored = assert_undo_restored(&config_path, &first, &transaction);
        assert!(restored["agent"].get("inspector").is_none(), "{restored}");
        assert_eq!(restored["provider"]["third"], serde_json::json!({}));
    });
}

#[test]
fn undo_still_restores_beside_reordered_keys_of_an_unmanaged_value() {
    with_isolated_home("undo-unmanaged-order", |home| {
        let (config_path, first, transaction) = install_then_override(home);
        edit_config(&config_path, |config| reverse_keys(config, "/provider"));
        let restored = assert_undo_restored(&config_path, &first, &transaction);
        let providers: Vec<&String> = restored["provider"].as_object().unwrap().keys().collect();
        assert_eq!(providers, ["second", "first"], "the user's order stays");
    });
}

#[test]
fn undo_still_restores_after_top_level_keys_moved_around() {
    with_isolated_home("undo-top-level-order", |home| {
        let (config_path, first, transaction) = install_then_override(home);
        edit_config(&config_path, |config| {
            let object = config.as_object_mut().unwrap();
            let permission = object.shift_remove("permission").expect("permission");
            let mut moved = serde_json::Map::new();
            moved.insert("permission".into(), permission);
            moved.extend(std::mem::take(object));
            *object = moved;
        });
        let restored = assert_undo_restored(&config_path, &first, &transaction);
        assert_eq!(
            restored.as_object().unwrap().keys().next().unwrap(),
            "permission"
        );
    });
}

#[test]
fn undo_without_an_edit_restores_the_file_byte_for_byte() {
    with_isolated_home("undo-no-edit", |home| {
        let (config_path, first, transaction) = install_then_override(home);
        assert_undo_restored(&config_path, &first, &transaction);
        assert_eq!(fs::read_to_string(&config_path).unwrap(), first);
    });
}

#[test]
fn undo_of_a_manifest_without_the_order_digest_restores_a_reordered_permission_block() {
    with_isolated_home("undo-older-manifest", |home| {
        let (config_path, first, transaction) = install_then_override(home);
        // The manifest as a version before the order digest wrote it.
        let manifest_path = crate::commands::backups::backup_root()
            .expect("backup root")
            .join("setup")
            .join(&transaction)
            .join("manifest.json");
        let mut manifest: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&manifest_path).unwrap()).unwrap();
        let operation = manifest["operations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|op| op["artifact"] == serde_json::json!({"type": "OpenCodeConfig"}))
            .expect("the opencode.json operation");
        assert!(
            operation
                .as_object_mut()
                .unwrap()
                .remove("post_apply_ordered_digest")
                .is_some(),
            "the apply recorded the order digest"
        );
        fs::write(&manifest_path, manifest.to_string()).unwrap();

        edit_config(&config_path, |config| reverse_keys(config, "/permission"));
        assert_undo_restored(&config_path, &first, &transaction);
    });
}
