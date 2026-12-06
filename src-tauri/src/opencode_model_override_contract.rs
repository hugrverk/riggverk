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
                &crate::commands::every_opencode_object(),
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
                &crate::commands::every_opencode_object(),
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
                &crate::commands::every_opencode_object(),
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
        // The file held no model before the override: the app's goes with it.
        assert!(cleared.get("model").is_none(), "{cleared}");
        assert!(cleared.get("small_model").is_none(), "{cleared}");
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

        // A record as an older version kept it: no role models and no per-path fields, so
        // nothing is proven.
        let workspace = home.join("workspace");
        let mut state = crate::managed_state::read_managed_state(&workspace).expect("record");
        for record in &mut state.artifacts {
            record.role_models.clear();
            record.owned_values = None;
            record.replaced.clear();
            record.origin_unknown.clear();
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

/// What the ownership record of `opencode.json` says the app added and replaced, through real
/// previews and applies against a temp HOME. The values are dummies; none may reach the record.
pub(crate) mod replaced_values {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};

    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{
        apply_setup, preview_setup, rollback_setup_transaction, SetupResult,
    };
    use crate::managed_state::{artifact_identity, read_managed_state, ManagedArtifactRecord};
    use crate::test_env::guard;

    const SURFACE: &str = "open_code_config";

    pub(super) struct Env {
        pub(super) base: PathBuf,
        pub(super) home: PathBuf,
        pub(super) ws: PathBuf,
        // Drop order matters: the bundle override and the environment go before the lock.
        bundle: Option<crate::setup_roots::test_bundle::Guard>,
        /// The Playwright variables of the process, which `EnvRestore` does not put back.
        playwright: Vec<(&'static str, Option<String>)>,
        _restore: guard::EnvRestore,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl Env {
        pub(super) fn new(label: &str) -> Self {
            let lock = guard::lock();
            let restore = guard::EnvRestore::capture();
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let base = std::env::temp_dir().join(format!("aw-replaced-{label}-{nanos}"));
            fs::create_dir_all(base.join("home")).expect("home");
            fs::create_dir_all(base.join("workspace")).expect("workspace");
            crate::test_env::set_test_user_dirs(&base.join("home"));
            let ws = base.join("workspace").canonicalize().expect("workspace");
            let playwright = PLAYWRIGHT_VARS
                .iter()
                .map(|name| (*name, std::env::var(name).ok()))
                .collect();
            unsafe {
                std::env::set_var("RIGGVERK_WORKSPACE_PATH", &ws);
                std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
                std::env::remove_var("CODEX_HOME");
                for name in PLAYWRIGHT_VARS {
                    std::env::remove_var(name);
                }
            }
            let home = crate::agent_targets::home_dir().expect("resolved home");
            Self {
                base,
                home,
                ws,
                bundle: None,
                playwright,
                _restore: restore,
                _lock: lock,
            }
        }

        pub(super) fn config(&self) -> PathBuf {
            self.home.join(".config/opencode/opencode.json")
        }

        pub(super) fn write_config(&self, config: &Value) {
            fs::create_dir_all(self.config().parent().unwrap()).unwrap();
            fs::write(self.config(), serde_json::to_string_pretty(config).unwrap()).unwrap();
        }

        /// The installed `opencode.json` after `edit`.
        pub(super) fn read_config_with(&self, edit: impl FnOnce(&mut Value)) -> Value {
            let mut config = self.read_config();
            edit(&mut config);
            config
        }

        pub(super) fn read_config(&self) -> Value {
            serde_json::from_str(&fs::read_to_string(self.config()).expect("opencode.json"))
                .expect("strict JSON")
        }

        pub(super) fn apply(&self) -> SetupResult {
            self.apply_surfaces(&[SURFACE])
        }

        pub(super) fn apply_surfaces(&self, surfaces: &[&str]) -> SetupResult {
            let surfaces: Vec<String> = surfaces.iter().map(|s| s.to_string()).collect();
            let plan = preview_setup(surfaces.clone()).expect("preview");
            assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
            let result = apply_setup(surfaces, false, plan.plan_fingerprint, plan.preview_token)
                .expect("apply");
            assert!(result.success, "apply: {}", result.message);
            self.assert_invariant();
            result
        }

        pub(super) fn record_of(&self, artifact: &ArtifactId) -> Option<ManagedArtifactRecord> {
            let identity = artifact_identity(artifact);
            read_managed_state(&self.ws)?
                .artifacts
                .into_iter()
                .find(|record| record.identity == identity)
        }

        pub(super) fn record(&self) -> ManagedArtifactRecord {
            self.record_of(&ArtifactId::OpenCodeConfig)
                .expect("opencode.json record")
        }

        pub(super) fn owned(&self) -> Vec<String> {
            self.record()
                .owned_values
                .unwrap_or_default()
                .into_keys()
                .collect()
        }

        /// The managed-state file as it is on disk.
        pub(super) fn state_text(&self) -> String {
            fs::read_to_string(crate::managed_state::managed_state_path(&self.ws))
                .expect("managed state")
        }

        /// The backup of `opencode.json` that transaction `id` made before it wrote.
        pub(super) fn backup(&self, id: &str) -> PathBuf {
            crate::commands::backups::backup_root()
                .expect("backup root")
                .join("setup")
                .join(id)
                .join("artifacts/opencode-config")
        }

        /// Ships a copy of the bundle whose `templates/opencode.json` `edit` changed, from now on.
        pub(super) fn ship_template(
            &mut self,
            edit: impl FnOnce(&mut serde_json::Map<String, Value>),
        ) {
            self.bundle = None;
            let bundle = self.base.join("bundle");
            let real = crate::setup_roots::bundled_root().expect("bundle");
            if !bundle.is_dir() {
                copy_tree(&real, &bundle);
            }
            let path = bundle.join("templates/opencode.json");
            let mut template: Value =
                serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            edit(template.as_object_mut().unwrap());
            fs::write(
                &path,
                serde_json::to_string_pretty(&template).unwrap() + "\n",
            )
            .unwrap();
            self.bundle = Some(crate::setup_roots::test_bundle::set(bundle));
        }

        pub(super) fn assert_invariant(&self) {
            crate::managed_state::assert_earlier_values_invariant(&self.ws, &self.home);
        }

        /// The record of `artifact` as text, to compare byte for byte.
        pub(super) fn record_text(&self, artifact: &ArtifactId) -> String {
            serde_json::to_string(&self.record_of(artifact).expect("record")).unwrap()
        }

        /// Rewrites the records of both OpenCode files as 2026.11.14 rewrites them: without
        /// `owned_values`, `replaced` and `origin_unknown`.
        pub(super) fn make_records_older(&self) {
            let mut state = read_managed_state(&self.ws).expect("state");
            for record in &mut state.artifacts {
                record.owned_values = None;
                record.replaced.clear();
                record.origin_unknown.clear();
            }
            crate::managed_state::write_managed_state_atomic(&self.ws, &state).expect("write");
        }

        /// Makes the next apply recreate tui.json without changing opencode.json.
        pub(super) fn remove_tui_config(&self) {
            fs::remove_file(self.home.join(".config/opencode/tui.json")).expect("remove tui.json");
        }

        /// Makes the next apply of the surface do something without touching `opencode.json` or
        /// `tui.json`: it removes the Playwright config file an earlier version left, written
        /// here as every version shipped it.
        pub(super) fn leave_an_earlier_playwright_config(&self) {
            let file =
                crate::commands::cursor_profile::default_playwright_mcp_config_path(&self.home);
            fs::create_dir_all(file.parent().unwrap()).expect("folder");
            fs::write(
                file,
                "{\n  \"browser\": {\n    \"browserName\": \"chromium\",\n    \"isolated\": true\n  }\n}\n",
            )
            .expect("earlier file");
        }

        /// What a preview of the surface shows, without its one-time fingerprint and token.
        pub(super) fn plan_text(&self) -> String {
            let mut plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
            plan.plan_fingerprint = None;
            plan.preview_token = None;
            serde_json::to_string(&plan).unwrap()
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            self.bundle = None;
            for (name, value) in &self.playwright {
                match value {
                    Some(value) => unsafe { std::env::set_var(name, value) },
                    None => unsafe { std::env::remove_var(name) },
                }
            }
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    const PLAYWRIGHT_VARS: [&str; 3] = [
        "PLAYWRIGHT_MCP_CONFIG_PATH",
        "PLAYWRIGHT_BROWSERS_PATH",
        "PLAYWRIGHT_MCP_VERSION",
    ];

    pub(super) fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).expect("create dir");
        for entry in fs::read_dir(from).expect("read dir") {
            let entry = entry.expect("entry");
            let target = to.join(entry.file_name());
            if entry.file_type().expect("file type").is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), target).expect("copy file");
            }
        }
    }

    pub(super) fn digest(value: &Value) -> String {
        crate::claude_settings::value_digest(value)
    }

    /// The value at a managed path (`agent.plan.permission`) of `config`.
    pub(super) fn at<'a>(config: &'a Value, path: &str) -> Option<&'a Value> {
        let mut parts = path.splitn(2, '.');
        let head = config.get(parts.next()?)?;
        match parts.next() {
            None => Some(head),
            Some(rest) if path.starts_with("agent.") => {
                let (name, field) = rest
                    .split_once('.')
                    .map_or((rest, None), |(n, f)| (n, Some(f)));
                let entry = head.get(name)?;
                match field {
                    None => Some(entry),
                    Some(field) => entry.get(field),
                }
            }
            Some(rest) => head.get(rest),
        }
    }

    /// A user's file with their own `share`, `permission` and Playwright entry, each holding a
    /// distinctive dummy string.
    fn users_config() -> Value {
        json!({
            "share": "manual",
            "permission": {"bash": {"*": "allow", "rm DUMMY-RULE-7f3a": "deny"}},
            "mcp": {
                "playwright": {
                    "type": "local",
                    "command": ["npx", "DUMMY-COMMAND-91c2"],
                    "environment": {"API_TOKEN": "DUMMY-SECRET-4b8e"},
                },
                "theirs": {"type": "remote", "url": "https://example.invalid/DUMMY-URL-2d6f"},
            },
            "provider": {"mine": {"options": {"apiKey": "DUMMY-KEY-c0d5"}}},
        })
    }

    const DUMMIES: [&str; 5] = [
        "DUMMY-RULE-7f3a",
        "DUMMY-COMMAND-91c2",
        "DUMMY-SECRET-4b8e",
        "DUMMY-URL-2d6f",
        "DUMMY-KEY-c0d5",
    ];

    #[test]
    fn a_fresh_install_owns_every_path_it_writes_and_the_objects_it_creates() {
        let env = Env::new("fresh");
        env.write_config(&json!({"provider": {"mine": {}}}));
        env.apply();
        let installed = env.read_config();
        let record = env.record();
        let owned = record.owned_values.clone().expect("owned values");
        for path in [
            "share",
            "autoupdate",
            "snapshot",
            "default_agent",
            "lsp",
            "compaction",
            "watcher",
            "permission",
            "mcp.playwright",
            "agent.plan.permission",
            "agent.explore.permission",
        ] {
            let value = at(&installed, path).unwrap_or_else(|| panic!("{path} written"));
            assert_eq!(owned.get(path), Some(&digest(value)), "{path}");
        }
        for object in ["mcp", "agent", "agent.plan", "agent.explore"] {
            assert!(owned.contains_key(object), "{object} created");
        }
        assert!(!owned.contains_key("provider"));
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
        assert!(record.origin_unknown.is_empty());
        env.assert_invariant();
    }

    #[test]
    fn a_fresh_install_over_the_users_values_points_to_them_and_never_holds_them() {
        let env = Env::new("users");
        env.write_config(&users_config());
        let before = fs::read(env.config()).unwrap();
        let result = env.apply();
        let record = env.record();
        let replaced: Vec<&str> = record.replaced.keys().map(String::as_str).collect();
        assert_eq!(replaced, ["mcp.playwright", "permission", "share"]);
        for (path, entry) in &record.replaced {
            assert_eq!(entry.transaction, result.transaction_id, "{path}");
            assert_eq!(
                entry.digest,
                digest(at(&users_config(), path).unwrap()),
                "{path}"
            );
            assert!(record.owned_values.as_ref().unwrap().contains_key(path));
        }
        // The objects were the user's: not created, so not owned.
        assert!(!env.owned().contains(&"mcp".to_string()));
        // The backup the entries name holds the file as it was.
        assert_eq!(
            fs::read(env.backup(&result.transaction_id)).unwrap(),
            before
        );
        let state = env.state_text();
        for dummy in DUMMIES {
            assert!(!state.contains(dummy), "{dummy} in the record");
        }
        env.assert_invariant();
    }

    /// The backup of `opencode.json` transaction `id` names in its manifest.
    fn backup_named_by_manifest(id: &str) -> PathBuf {
        let folder = crate::commands::backups::backup_root()
            .unwrap()
            .join("setup")
            .join(id);
        let manifest: Value =
            serde_json::from_str(&fs::read_to_string(folder.join("manifest.json")).unwrap())
                .unwrap();
        let artifact = serde_json::to_value(ArtifactId::OpenCodeConfig).unwrap();
        let rel = manifest["operations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|op| op["artifact"] == artifact)
            .and_then(|op| op["backup_rel"].as_str())
            .expect("backup_rel of opencode.json");
        folder.join(rel)
    }

    #[test]
    fn every_replaced_entry_resolves_to_its_earlier_value() {
        let mut env = Env::new("resolve");
        let mut users = users_config();
        users["agent"] = json!({"inspector": {"model": "mine/pin"}});
        env.write_config(&users);
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        let first = env.apply();
        // A later write carries the entries forward; the first backup still holds the values.
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        let record = env.record();
        assert!(record.replaced.contains_key("agent.inspector.model"));
        for (path, entry) in &record.replaced {
            assert_eq!(entry.transaction, first.transaction_id, "{path}");
            let backup: Value = serde_json::from_str(
                &fs::read_to_string(backup_named_by_manifest(&entry.transaction)).expect("backup"),
            )
            .unwrap();
            let earlier = at(&backup, path).unwrap_or_else(|| panic!("{path} in the backup"));
            assert_eq!(digest(earlier), entry.digest, "{path}");
        }
    }

    #[test]
    fn a_value_equal_to_the_apps_is_never_owned() {
        let env = Env::new("equal");
        let template: Value = serde_json::from_str(
            &fs::read_to_string(
                crate::setup_roots::bundled_root()
                    .unwrap()
                    .join("templates/opencode.json"),
            )
            .unwrap(),
        )
        .unwrap();
        env.write_config(&json!({
            "snapshot": template["snapshot"].clone(),
            "watcher": template["watcher"].clone(),
        }));
        env.apply();
        let owned = env.owned();
        assert!(!owned.contains(&"snapshot".to_string()), "{owned:?}");
        assert!(!owned.contains(&"watcher".to_string()), "{owned:?}");
        assert!(owned.contains(&"share".to_string()));
        assert!(env.record().replaced.is_empty());
    }

    #[test]
    fn a_template_change_keeps_the_first_earlier_value_and_follows_the_new_one() {
        let mut env = Env::new("template");
        env.write_config(&users_config());
        env.apply();
        let first = env.record();

        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
            template.insert("compaction".into(), json!({"auto": false}));
        });
        env.apply();
        let second = env.record();
        assert_eq!(second.replaced, first.replaced);
        let owned = second.owned_values.unwrap();
        assert_eq!(owned["share"], digest(&json!("auto")));
        assert_eq!(owned["compaction"], digest(&json!({"auto": false})));
        env.assert_invariant();
    }

    #[test]
    fn a_cleared_override_gives_the_users_models_back_and_ends_their_entries() {
        let env = Env::new("override");
        env.write_config(&json!({
            "model": "mine/main",
            "agent": {"inspector": {"model": "mine/pin"}},
        }));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/critic".into()),
        )
        .expect("override");
        let set = env.apply();
        let record = env.record();
        for path in ["model", "agent.inspector.model"] {
            assert_eq!(
                record.replaced[path].transaction, set.transaction_id,
                "{path}"
            );
        }
        env.assert_invariant();

        crate::commands::reset_opencode_model_selection().expect("reset");
        env.apply();
        let installed = env.read_config();
        // The write puts the user's models back where the override's were, and the app's
        // `small_model`, which went over nothing, goes.
        assert_eq!(installed["agent"]["inspector"]["model"], "mine/pin");
        assert_eq!(installed["model"], "mine/main");
        assert!(installed.get("small_model").is_none(), "{installed}");
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        for path in ["model", "small_model", "agent.inspector.model"] {
            assert!(!owned.contains_key(path), "{path}");
            assert!(!record.replaced.contains_key(path), "{path}");
        }
        env.assert_invariant();
    }

    #[test]
    fn a_value_the_user_changes_is_no_longer_owned_and_loses_its_earlier_value() {
        let env = Env::new("user-change");
        env.write_config(&users_config());
        env.apply();
        let first = env.record();
        let mut edited = env.read_config();
        edited["share"] = json!("auto");
        env.write_config(&edited);
        // The file is now a conflict; an apply of another surface writes the record.
        env.apply_surfaces(&["open_code_rules"]);
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        assert!(!owned.contains_key("share"));
        assert!(!record.replaced.contains_key("share"));
        let mut expected_owned = first.owned_values.clone().unwrap();
        expected_owned.remove("share");
        assert_eq!(owned, expected_owned);
        let mut expected_replaced = first.replaced.clone();
        expected_replaced.remove("share");
        assert_eq!(record.replaced, expected_replaced);
        assert_eq!(record.hash, first.hash, "the record hash stays");
        env.assert_invariant();
    }

    #[test]
    fn an_apply_that_writes_nothing_owns_nothing_new() {
        let env = Env::new("no-change");
        env.write_config(&users_config());
        env.apply();
        let before = env.state_text();
        env.apply_surfaces(&["open_code_rules"]);
        assert_eq!(env.record(), {
            let mut state: crate::managed_state::ManagedState =
                serde_json::from_str(&before).unwrap();
            let identity = artifact_identity(&ArtifactId::OpenCodeConfig);
            state.artifacts.retain(|record| record.identity == identity);
            state.artifacts.remove(0)
        });
    }

    fn real_template() -> serde_json::Map<String, Value> {
        let text = fs::read_to_string(
            crate::setup_roots::bundled_root()
                .unwrap()
                .join("templates/opencode.json"),
        )
        .unwrap();
        match serde_json::from_str(&text).unwrap() {
            Value::Object(map) => map,
            _ => panic!("template is not an object"),
        }
    }

    #[test]
    fn an_older_record_owns_its_playwright_entry_and_marks_what_it_cannot_place() {
        let mut env = Env::new("older");
        // The version that wrote the file shipped no `lsp`.
        env.ship_template(|template| {
            template.shift_remove("lsp");
        });
        env.write_config(&json!({"provider": {"mine": {}}}));
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("lsp".into(), real_template()["lsp"].clone());
            template.insert("share".into(), json!("auto"));
            template["mcp"]["playwright"]["command"]
                .as_array_mut()
                .unwrap()
                .push(json!("--headless"));
        });
        env.apply();
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        // Every path the write set is the app's; `lsp` (added) and the Playwright entry are the
        // app's without a mark, every other path the file held is of unknown origin, also where
        // the value was equal (`permission`).
        for path in ["lsp", "mcp.playwright", "share", "permission"] {
            assert!(owned.contains_key(path), "{path}");
        }
        assert!(!owned.contains_key("mcp"), "the object was there");
        assert!(record.origin_unknown.contains("share"));
        assert!(record.origin_unknown.contains("permission"));
        assert!(!record.origin_unknown.contains("lsp"));
        assert!(!record.origin_unknown.contains("mcp.playwright"));
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
        env.assert_invariant();
    }

    #[test]
    fn a_value_of_unknown_origin_is_never_recorded_as_the_users_after_two_template_changes() {
        let mut env = Env::new("older-twice");
        env.write_config(&json!({}));
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        env.ship_template(|template| {
            template.insert("share".into(), json!("manual"));
        });
        env.apply();
        let record = env.record();
        assert_eq!(
            record.owned_values.unwrap()["share"],
            digest(&json!("manual"))
        );
        // Every leaf the template sets was in the file at the first write: all of unknown origin,
        // except the Playwright entry, which is the app's.
        let template = real_template();
        let mut expected: std::collections::BTreeSet<String> = template
            .keys()
            .filter(|key| !["$schema", "mcp", "agent"].contains(&key.as_str()))
            .cloned()
            .collect();
        for name in template["agent"].as_object().unwrap().keys() {
            expected.insert(format!("agent.{name}.permission"));
        }
        assert_eq!(record.origin_unknown, expected);
        assert!(record.origin_unknown.contains("share"));
        assert!(record.origin_unknown.contains("agent.plan.permission"));
        assert!(!record.origin_unknown.contains("mcp.playwright"));
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
        env.assert_invariant();
    }

    #[test]
    fn an_older_record_stays_as_it_is_until_a_write() {
        let env = Env::new("older-kept");
        env.write_config(&users_config());
        env.apply();
        env.make_records_older();
        let older = env.record_text(&ArtifactId::OpenCodeConfig);
        let older_tui = env.record_text(&ArtifactId::OpenCodeTui);
        // A NoChange plan of both files, beside the removal of an earlier file of the surface.
        env.leave_an_earlier_playwright_config();
        let planned = crate::setup_transaction::plan_artifacts_for_surfaces(
            &[crate::setup_lifecycle::SetupSurfaceId::OpenCodeConfig],
            &env.ws,
            &env.home,
        )
        .unwrap();
        for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
            let kind = planned
                .iter()
                .find(|p| p.artifact == artifact)
                .unwrap()
                .kind;
            assert_eq!(
                kind,
                crate::setup_lifecycle::OperationKind::NoChange,
                "{artifact:?}"
            );
        }
        env.apply();
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), older);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeTui), older_tui);
        // An apply of another surface.
        env.apply_surfaces(&["open_code_rules"]);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), older);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeTui), older_tui);
        assert!(env.record().owned_values.is_none());
    }

    #[test]
    fn an_older_record_whose_file_changed_is_a_conflict_and_stays_as_it_is() {
        let env = Env::new("older-conflict");
        env.write_config(&json!({}));
        env.apply();
        env.make_records_older();
        let older = env.record_text(&ArtifactId::OpenCodeConfig);
        let mut edited = env.read_config();
        edited["share"] = json!("manual");
        env.write_config(&edited);
        let bytes = fs::read(env.config()).unwrap();
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(!plan.conflicts.is_empty(), "{}", plan.summary);
        env.apply_surfaces(&["open_code_rules"]);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), older);
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
    }

    #[test]
    fn a_file_that_is_not_strict_json_is_never_read_into_the_record() {
        let env = Env::new("jsonc");
        env.write_config(&json!({}));
        env.apply();
        let recorded = env.record_text(&ArtifactId::OpenCodeConfig);
        for text in [
            "{\n  // DUMMY-COMMENT-a1b2\n  \"share\": \"DUMMY-SHARE-e5f6\"\n}\n",
            "[\"DUMMY-ARRAY-c3d4\"]\n",
        ] {
            fs::write(env.config(), text).unwrap();
            // The rules file is created again, so the apply writes the record.
            let _ = fs::remove_file(env.home.join(".config/opencode/AGENTS.md"));
            env.apply_surfaces(&["open_code_rules"]);
            assert_eq!(
                env.record_text(&ArtifactId::OpenCodeConfig),
                recorded,
                "{text}"
            );
            assert_eq!(fs::read_to_string(env.config()).unwrap(), text);
        }
        assert!(!env.state_text().contains("DUMMY"));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_gives_no_presence_and_leaves_the_record_as_it_was() {
        let env = Env::new("linked");
        env.write_config(&json!({}));
        env.apply();
        let recorded = env.record_text(&ArtifactId::OpenCodeConfig);
        assert!(!env.owned().is_empty());
        let target = env.base.join("elsewhere.json");
        let mut other = env.read_config();
        other["share"] = json!("manual");
        other["provider"] = json!({"mine": {"options": {"apiKey": "DUMMY-KEY-9a8b"}}});
        fs::write(&target, serde_json::to_string_pretty(&other).unwrap()).unwrap();
        let bytes = fs::read(&target).unwrap();
        fs::remove_file(env.config()).unwrap();
        std::os::unix::fs::symlink(&target, env.config()).unwrap();
        env.apply_surfaces(&["open_code_rules"]);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), recorded);
        assert_eq!(fs::read(&target).unwrap(), bytes);
        assert!(fs::symlink_metadata(env.config())
            .unwrap()
            .file_type()
            .is_symlink());
        assert!(!env.state_text().contains("DUMMY"));
    }

    /// The status as the app shows it. The uninstall preview is left out: there the per-path
    /// fields decide what goes (see the `uninstall` module), as they do with the target off.
    pub(crate) fn status_text() -> String {
        let status = crate::commands::get_installation_status(vec![]).expect("status");
        serde_json::to_string(&status).unwrap()
    }

    /// A preview and an apply of a template change, from the same file and the same record:
    /// the plan as shown, the status and uninstall preview before and after, the bytes written and
    /// the record `hash`.
    fn plan_bytes_and_hash(env: &Env) -> (String, String, Vec<u8>, String) {
        let plan = env.plan_text() + &status_text();
        env.apply();
        let after = status_text();
        let hash = env.record().hash;
        let installed = crate::setup_fingerprint::artifact_installed_managed_digest(
            &ArtifactId::OpenCodeConfig,
            &env.ws,
            &env.home,
        )
        .unwrap();
        assert_eq!(
            hash, installed,
            "the record hash is the installed projection"
        );
        (plan, after, fs::read(env.config()).unwrap(), hash)
    }

    #[test]
    fn the_recorded_paths_change_no_plan_byte_or_hash() {
        let mut env = Env::new("no-behaviour");
        let mut users = users_config();
        users["agent"] = json!({"inspector": {"model": "mine/pin"}});
        env.write_config(&users);
        env.apply();
        assert!(!env.record().replaced.is_empty());
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        let file = fs::read(env.config()).unwrap();
        let state = env.state_text();

        let with_fields = plan_bytes_and_hash(&env);
        // The same file under the same record without the new fields, as 2026.11.14 keeps it.
        fs::write(env.config(), &file).unwrap();
        fs::write(crate::managed_state::managed_state_path(&env.ws), &state).unwrap();
        env.make_records_older();
        let without = plan_bytes_and_hash(&env);
        assert_eq!(with_fields, without);
    }

    fn undo(env: &Env, result: &SetupResult) {
        let rolled =
            rollback_setup_transaction(result.transaction_id.clone(), false).expect("undo");
        assert!(rolled.success, "undo: {}", rolled.message);
        env.assert_invariant();
    }

    /// Every path the record owns is in the file with the owned digest.
    fn assert_owns_only_what_the_file_holds(env: &Env) {
        let installed = env.read_config();
        for (path, owned) in env.record().owned_values.unwrap_or_default() {
            let value = at(&installed, &path).unwrap_or_else(|| panic!("{path} owned, absent"));
            let object = path == "mcp"
                || path == "agent"
                || (path.starts_with("agent.") && path.matches('.').count() == 1);
            if object {
                assert!(value.is_object(), "{path}");
                continue;
            }
            assert_eq!(digest(value), owned, "{path}");
        }
    }

    #[test]
    fn the_undo_of_a_write_owns_nothing_of_what_it_took_out() {
        let env = Env::new("undo-write");
        env.write_config(&json!({"provider": {"mine": {}}}));
        env.apply();
        let first = env.record();
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        let pinned = env.apply();
        assert!(env.owned().contains(&"agent.inspector.model".to_string()));
        undo(&env, &pinned);
        let record = env.record();
        for role in super::ROLES {
            assert!(
                at(&env.read_config(), &format!("agent.{role}")).is_none(),
                "{role}"
            );
        }
        assert_eq!(record.owned_values, first.owned_values);
        assert_eq!(record.replaced, first.replaced);
        assert_owns_only_what_the_file_holds(&env);
    }

    #[test]
    fn a_reset_drops_the_role_entries_the_app_created_and_keeps_an_empty_one_of_the_users() {
        let env = Env::new("reset-objects");
        env.write_config(&json!({"agent": {"inspector": {}}, "provider": {"mine": {}}}));
        crate::commands::update_opencode_model_selection(
            String::new(),
            String::new(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        env.apply();
        assert_eq!(
            env.read_config()["agent"]["inspector"]["model"],
            "cheap/fast"
        );
        crate::commands::reset_opencode_model_selection().expect("reset");
        env.apply();
        let config = env.read_config();
        assert_eq!(config["agent"]["inspector"], json!({}), "{config}");
        for role in ["repo-scout", "sentinel", "verifier", "scribe"] {
            assert!(config["agent"].get(role).is_none(), "{role}: {config}");
        }
        assert_owns_only_what_the_file_holds(&env);
    }

    #[test]
    fn under_a_record_without_per_path_fields_a_reset_leaves_the_emptied_role_entries() {
        let env = Env::new("reset-objects-older");
        env.write_config(&json!({"provider": {"mine": {}}}));
        crate::commands::update_opencode_model_selection(
            String::new(),
            String::new(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        env.apply();
        // As 2026.11.15 kept the record: it never said who created an object.
        env.make_records_older();
        crate::commands::reset_opencode_model_selection().expect("reset");
        env.apply();
        let config = env.read_config();
        for role in super::ROLES {
            assert_eq!(config["agent"][role], json!({}), "{role}: {config}");
        }
    }

    #[test]
    fn the_undo_of_a_first_write_beside_an_edit_keeps_the_users_empty_objects() {
        let env = Env::new("undo-objects");
        let users = json!({"mcp": {}, "agent": {"plan": {}}, "provider": {"mine": {}}});
        env.write_config(&users);
        let first = env.apply();
        // An edit of a key the app does not manage: the undo merges instead of copying the backup.
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        undo(&env, &first);
        let mut expected = users;
        expected["provider"]["mine"] = json!({"later": 1});
        assert_eq!(env.read_config(), expected);
        drop(env);
        // The same undo over a file without those objects takes out the ones the write created.
        let env = Env::new("undo-objects-created");
        env.write_config(&json!({"provider": {"mine": {}}}));
        let first = env.apply();
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        undo(&env, &first);
        assert_eq!(
            env.read_config(),
            json!({"provider": {"mine": {"later": 1}}})
        );
    }

    #[test]
    fn the_undo_of_a_write_that_took_a_value_out_owns_it_again() {
        let env = Env::new("undo-removal");
        env.write_config(&json!({"agent": {"inspector": {"model": "mine/pin"}}}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/critic".into()),
        )
        .expect("override");
        let pinned = env.apply();
        crate::commands::reset_opencode_model_selection().expect("reset");
        let cleared = env.apply();
        assert!(!env.owned().contains(&"agent.inspector.model".to_string()));
        undo(&env, &cleared);
        assert_eq!(
            at(&env.read_config(), "agent.inspector.model"),
            Some(&json!("strong/critic"))
        );
        let record = env.record();
        assert_eq!(
            record.owned_values.unwrap()["agent.inspector.model"],
            digest(&json!("strong/critic"))
        );
        assert_eq!(
            record.replaced["agent.inspector.model"].transaction,
            pinned.transaction_id
        );
        assert_owns_only_what_the_file_holds(&env);
    }

    #[test]
    fn the_undo_of_another_apply_keeps_the_ownership_the_user_ended() {
        let env = Env::new("undo-other");
        env.write_config(&users_config());
        env.apply();
        let first = env.record();
        let mut edited = env.read_config();
        edited["share"] = json!("auto");
        env.write_config(&edited);
        let other = env.apply_surfaces(&["open_code_rules"]);
        assert!(!env.owned().contains(&"share".to_string()));
        undo(&env, &other);
        let record = env.record();
        assert!(!record.owned_values.clone().unwrap().contains_key("share"));
        assert!(!record.replaced.contains_key("share"));
        assert!(record.replaced.contains_key("permission"));
        assert_eq!(
            record.hash, first.hash,
            "an undo leaves the record hash as it was"
        );
        assert_eq!(record.role_models, first.role_models);
        assert_owns_only_what_the_file_holds(&env);
    }

    #[test]
    fn a_file_adopted_without_a_write_owns_nothing() {
        let env = Env::new("adopted");
        env.write_config(&json!({}));
        env.apply();
        // The record is lost; the file is still what an install makes of it.
        let identity = artifact_identity(&ArtifactId::OpenCodeConfig);
        let mut state = read_managed_state(&env.ws).unwrap();
        state.artifacts.retain(|record| record.identity != identity);
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        env.remove_tui_config();
        env.apply();
        let record = env.record();
        assert_eq!(record.owned_values, Some(Default::default()));
        assert!(record.replaced.is_empty() && record.origin_unknown.is_empty());
    }

    #[test]
    fn an_older_value_equal_at_the_first_write_is_never_recorded_as_the_users() {
        let mut env = Env::new("older-equal");
        env.write_config(&json!({}));
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        let first = env.record();
        assert!(first.owned_values.unwrap().contains_key("permission"));
        assert!(first.origin_unknown.contains("permission"));
        env.ship_template(|template| {
            template["permission"]
                .as_object_mut()
                .unwrap()
                .insert("zz-rule".into(), json!("ask"));
        });
        env.apply();
        let record = env.record();
        assert!(record.owned_values.unwrap().contains_key("permission"));
        assert!(record.origin_unknown.contains("permission"));
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
    }

    #[test]
    fn the_users_models_an_older_record_never_set_stay_theirs() {
        let mut env = Env::new("older-models");
        let users = json!({
            "model": "mine/DUMMY-MAIN-77aa",
            "agent": {"inspector": {"model": "mine/DUMMY-PIN-88bb"}},
        });
        env.write_config(&users);
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        let first = env.record();
        for path in ["model", "agent.inspector.model"] {
            assert!(
                !first.owned_values.as_ref().unwrap().contains_key(path),
                "{path}"
            );
            assert!(!first.origin_unknown.contains(path), "{path}");
        }
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/critic".into()),
        )
        .expect("override");
        // Under a record, an override over the user's own models is a conflict the planner
        // leaves to them: nothing is written, and the record stays as it was.
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(!plan.conflicts.is_empty(), "{}", plan.summary);
        let recorded = env.record_text(&ArtifactId::OpenCodeConfig);
        let bytes = fs::read(env.config()).unwrap();
        env.apply_surfaces(&["open_code_rules"]);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), recorded);
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
        assert!(!env.state_text().contains("DUMMY"));
    }

    #[test]
    fn an_override_an_older_record_set_stays_of_unknown_origin() {
        let mut env = Env::new("older-override");
        env.write_config(&json!({}));
        crate::commands::update_opencode_model_selection(
            "main/one".into(),
            "main/small".into(),
            None,
            Some("strong/one".into()),
        )
        .expect("override");
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        crate::commands::update_opencode_model_selection(
            "main/two".into(),
            "main/small".into(),
            None,
            Some("strong/two".into()),
        )
        .expect("override");
        env.apply();
        let record = env.record();
        let owned = record.owned_values.unwrap();
        for path in ["model", "agent.inspector.model"] {
            assert!(owned.contains_key(path), "{path}");
            assert!(record.origin_unknown.contains(path), "{path}");
            assert!(!record.replaced.contains_key(path), "{path}");
        }
    }

    #[test]
    fn an_older_records_playwright_entry_is_the_apps_whenever_the_planner_lets_the_write_through() {
        let mut env = Env::new("older-holds");
        env.write_config(&json!({}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        env.apply();
        // A record as a version before `role_models` kept it: its hash digests every role model.
        env.make_records_older();
        let mut state = read_managed_state(&env.ws).unwrap();
        for record in &mut state.artifacts {
            record.role_models.clear();
        }
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        // After the reset the pins are no longer proven, so the managed projection differs from
        // the record's hash; the planner still lets an update through (`opencode_record_holds`).
        crate::commands::reset_opencode_model_selection().expect("reset");
        let projection = crate::setup_fingerprint::artifact_installed_managed_digest(
            &ArtifactId::OpenCodeConfig,
            &env.ws,
            &env.home,
        )
        .unwrap();
        assert_ne!(projection, env.record().hash);
        env.ship_template(|template| {
            template["mcp"]["playwright"]["command"]
                .as_array_mut()
                .unwrap()
                .push(json!("--headless"));
        });
        env.apply();
        let record = env.record();
        assert!(record.owned_values.unwrap().contains_key("mcp.playwright"));
        assert!(
            !record.replaced.contains_key("mcp.playwright"),
            "{:?}",
            record.replaced
        );
        assert!(!record.origin_unknown.contains("mcp.playwright"));
    }

    #[test]
    fn an_override_change_over_a_hand_edit_is_a_conflict_and_ends_the_ownership() {
        let env = Env::new("undo-edited");
        env.write_config(&json!({}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/one".into()),
        )
        .expect("override");
        env.apply();
        let mut edited = env.read_config();
        edited["agent"]["inspector"]["model"] = json!("mine/hand");
        env.write_config(&edited);
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/two".into()),
        )
        .expect("override");
        // The planner leaves the hand edit to the user: the change of the override is a conflict,
        // so there is no write to undo, and the next apply ends the ownership.
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(!plan.conflicts.is_empty(), "{}", plan.summary);
        env.apply_surfaces(&["open_code_rules"]);
        assert!(!env.owned().contains(&"agent.inspector.model".to_string()));
        assert_owns_only_what_the_file_holds(&env);
    }

    #[test]
    fn after_the_undo_of_a_write_that_recreated_the_file_the_record_owns_nothing_absent() {
        let env = Env::new("undo-recreated");
        env.write_config(&json!({}));
        env.apply();
        fs::remove_file(env.config()).unwrap();
        let plan = preview_setup(vec![SURFACE.to_string()]).expect("preview");
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let recreated = env.apply();
        let rolled =
            rollback_setup_transaction(recreated.transaction_id.clone(), false).expect("undo");
        assert!(rolled.success, "undo: {}", rolled.message);
        assert!(!env.config().exists());
        let record = env.record();
        assert_eq!(record.owned_values, Some(Default::default()), "{record:?}");
        // A retried undo finds the same file: nothing more to end.
        assert_eq!(
            crate::managed_state::end_opencode_ownership_the_files_lack(
                env.state_text().as_bytes(),
                &env.ws,
                &env.home,
            ),
            None
        );
    }

    #[test]
    fn a_pin_the_user_edits_after_the_reset_is_not_claimed_by_the_next_write() {
        let env = Env::new("edited-after-reset");
        env.write_config(&json!({}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        env.apply();
        assert!(env.owned().contains(&"agent.inspector.model".to_string()));
        crate::commands::reset_opencode_model_selection().expect("reset");
        let mut edited = env.read_config();
        edited["agent"]["inspector"]["model"] = json!("mine/DUMMY-HAND-5e6f");
        env.write_config(&edited);
        env.apply();
        let installed = env.read_config();
        assert_eq!(
            installed["agent"]["inspector"]["model"],
            "mine/DUMMY-HAND-5e6f"
        );
        assert!(installed["agent"].get("sentinel").is_none(), "{installed}");
        let record = env.record();
        assert!(!record
            .owned_values
            .unwrap()
            .contains_key("agent.inspector.model"));
        assert!(!record.replaced.contains_key("agent.inspector.model"));
    }

    #[test]
    fn an_absent_path_written_again_keeps_its_earlier_value() {
        let env = Env::new("written-again");
        env.write_config(&json!({"agent": {"inspector": {"model": "mine/DUMMY-PIN-1a2b"}}}));
        // The main models follow the bundled default, so only the role model changes.
        let critic = |model: &str| {
            crate::commands::update_opencode_model_selection(
                String::new(),
                String::new(),
                None,
                Some(model.into()),
            )
            .expect("override")
        };
        critic("strong/one");
        let first = env.apply();
        // The backup is away: the earlier pin cannot be proven, so the reset takes the app's pin
        // out and puts nothing back.
        let backups = crate::commands::backups::backup_root().unwrap();
        let away = env.base.join("backups-away");
        fs::rename(&backups, &away).unwrap();
        crate::commands::reset_opencode_model_selection().expect("reset");
        env.apply();
        assert!(at(&env.read_config(), "agent.inspector.model").is_none());
        let later = env.base.join("backups-later");
        fs::rename(&backups, &later).unwrap();
        fs::rename(&away, &backups).unwrap();
        critic("strong/two");
        env.apply();
        let record = env.record();
        assert_eq!(
            record.owned_values.unwrap()["agent.inspector.model"],
            digest(&json!("strong/two"))
        );
        let entry = &record.replaced["agent.inspector.model"];
        assert_eq!(entry.transaction, first.transaction_id);
        assert_eq!(entry.digest, digest(&json!("mine/DUMMY-PIN-1a2b")));
    }

    #[test]
    fn a_value_of_unknown_origin_the_user_changes_is_theirs() {
        let mut env = Env::new("unknown-changed");
        env.write_config(&json!({}));
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        assert!(env.record().origin_unknown.contains("share"));
        let mut edited = env.read_config();
        edited["share"] = json!("manual");
        env.write_config(&edited);
        env.apply_surfaces(&["open_code_rules"]);
        let record = env.record();
        assert!(!record.owned_values.unwrap().contains_key("share"));
        assert!(!record.origin_unknown.contains("share"));
    }

    #[test]
    fn the_undo_of_another_apply_keeps_the_earlier_value_of_an_absent_path() {
        let env = Env::new("undo-absent");
        env.write_config(&json!({"agent": {"inspector": {"model": "mine/DUMMY-PIN-3c4d"}}}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/one".into()),
        )
        .expect("override");
        let set = env.apply();
        // The backup of that write is gone: the reset takes the app's pin out and puts nothing
        // back, so the path is absent with its entry.
        fs::remove_dir_all(
            env.backup(&set.transaction_id)
                .parent()
                .unwrap()
                .parent()
                .unwrap(),
        )
        .unwrap();
        crate::commands::reset_opencode_model_selection().expect("reset");
        env.apply();
        assert!(at(&env.read_config(), "agent.inspector.model").is_none());
        let other = env.apply_surfaces(&["open_code_rules"]);
        undo(&env, &other);
        let record = env.record();
        assert_eq!(
            record.replaced["agent.inspector.model"].transaction,
            set.transaction_id
        );
        assert!(!record
            .owned_values
            .unwrap()
            .contains_key("agent.inspector.model"));
    }

    #[test]
    fn the_undo_of_another_apply_keeps_a_mark_of_unknown_origin() {
        let mut env = Env::new("undo-unknown");
        env.write_config(&json!({}));
        env.apply();
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        env.apply();
        // The user changes another owned path; the next apply ends it, its undo keeps that end.
        let mut edited = env.read_config();
        edited["snapshot"] = json!(false);
        env.write_config(&edited);
        let other = env.apply_surfaces(&["open_code_rules"]);
        assert!(!env.owned().contains(&"snapshot".to_string()));
        undo(&env, &other);
        let record = env.record();
        assert!(record.origin_unknown.contains("share"));
        assert!(record.origin_unknown.contains("permission"));
        assert!(!record.origin_unknown.contains("snapshot"));
        assert!(!record.owned_values.unwrap().contains_key("snapshot"));
    }

    #[test]
    fn the_undo_of_the_first_write_over_a_users_file_leaves_no_record_of_it() {
        let env = Env::new("undo-first");
        // Another surface first, so there is a state to put back.
        env.apply_surfaces(&["open_code_rules"]);
        env.write_config(&users_config());
        let before = fs::read(env.config()).unwrap();
        let first = env.apply();
        assert!(!env.record().replaced.is_empty());
        undo(&env, &first);
        assert!(env.record_of(&ArtifactId::OpenCodeConfig).is_none());
        assert_eq!(fs::read(env.config()).unwrap(), before);
    }

    #[test]
    fn no_earlier_value_reaches_the_state_the_manifests_or_the_results() {
        let env = Env::new("secrecy");
        let mut users = users_config();
        users["share"] = json!("DUMMY-SHARE-0f1e");
        users["model"] = json!("mine/DUMMY-MODEL-2d3c");
        users["small_model"] = json!("mine/DUMMY-SMALL-4b5a");
        users["agent"] = json!({"inspector": {"model": "mine/DUMMY-PIN-6978"}});
        env.write_config(&users);
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            Some("strong/critic".into()),
        )
        .expect("override");
        let set = env.apply();
        crate::commands::reset_opencode_model_selection().expect("reset");
        let cleared = env.apply();
        let rolled =
            rollback_setup_transaction(cleared.transaction_id.clone(), false).expect("undo");
        assert!(rolled.success, "undo: {}", rolled.message);
        let manifest = |id: &str| {
            fs::read_to_string(
                crate::commands::backups::backup_root()
                    .unwrap()
                    .join("setup")
                    .join(id)
                    .join("manifest.json"),
            )
            .unwrap()
        };
        let undone = manifest(&cleared.transaction_id);
        assert!(
            undone.contains("settings_put_back"),
            "the undo saved what it put back"
        );
        let shown = [
            env.state_text(),
            manifest(&set.transaction_id),
            undone,
            serde_json::to_string(&set).unwrap(),
            serde_json::to_string(&cleared).unwrap(),
            serde_json::to_string(&rolled).unwrap(),
        ];
        for text in &shown {
            assert!(!text.contains("DUMMY"), "an earlier value in {text}");
        }
    }

    #[test]
    fn a_user_value_in_mcp_or_agent_that_is_no_object_is_never_recorded_as_created() {
        let env = Env::new("not-objects");
        env.write_config(&json!({"mcp": "DUMMY-MCP-7a8b", "agent": 5}));
        // The merge writes no object over them, so the written file never validates and the
        // apply fails; nothing is recorded. (The failed apply leaves the merged file in place:
        // its rollback finds the file changed since the apply.)
        let surfaces = vec![SURFACE.to_string()];
        let plan = preview_setup(surfaces.clone()).expect("preview");
        let result =
            apply_setup(surfaces, false, plan.plan_fingerprint, plan.preview_token).expect("apply");
        assert!(!result.success);
        let installed = env.read_config();
        assert_eq!(installed["mcp"], "DUMMY-MCP-7a8b");
        assert_eq!(installed["agent"], 5);
        assert!(env.record_of(&ArtifactId::OpenCodeConfig).is_none());
    }

    /// Where an apply stops when it crashes after it wrote the OpenCode files.
    #[derive(Clone, Copy, PartialEq)]
    pub(super) enum Crash {
        /// After the managed state was written, before the transaction was marked complete.
        AfterStateWrite,
        /// After the last operation's status was saved, before the managed state was written.
        BeforeStateWrite,
        /// Right after the write of `artifact`, before its applied status was saved.
        FileWriteInFlight,
    }

    pub(super) fn manifest_path_of(id: &str) -> PathBuf {
        manifest_path(id)
    }

    fn manifest_path(id: &str) -> PathBuf {
        crate::commands::backups::backup_root()
            .unwrap()
            .join("setup")
            .join(id)
            .join("manifest.json")
    }

    /// Leaves transaction `result` on disk as `crash` would have, then lets the next apply
    /// recover it (an apply reconciles interrupted transactions before it checks its preview).
    /// Call it after the user changed a managed key of `artifact`'s file: the rollback keeps that
    /// file; `artifact`'s operation must end `Failed`.
    pub(super) fn crash_and_recover(
        env: &Env,
        result: &SetupResult,
        crash: Crash,
        artifact: &ArtifactId,
    ) {
        let path = manifest_path(&result.transaction_id);
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        manifest["transaction_status"] = json!("applying");
        if crash != Crash::AfterStateWrite {
            // The state as it was before the transaction: its snapshot.
            let snapshot = path.with_file_name("managed-state.previous.json");
            fs::write(
                crate::managed_state::managed_state_path(&env.ws),
                fs::read(snapshot).unwrap(),
            )
            .unwrap();
        }
        let wanted = serde_json::to_value(artifact).unwrap();
        if crash == Crash::FileWriteInFlight {
            for op in manifest["operations"].as_array_mut().unwrap() {
                if op["artifact"] == wanted {
                    let op = op.as_object_mut().unwrap();
                    op.insert("apply_status".into(), json!("in_flight"));
                    op.insert("validation_status".into(), json!("pending"));
                    op.remove("post_apply_digest");
                    op.remove("post_apply_full_digest");
                }
            }
        }
        fs::write(&path, manifest.to_string()).unwrap();
        let _ = apply_setup(vec![SURFACE.to_string()], false, None, None);
        let manifest: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let op = manifest["operations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|op| op["artifact"] == wanted)
            .unwrap();
        assert_eq!(op["rollback_status"], "failed", "{manifest}");
        env.assert_invariant();
    }

    /// The user's file, a first write over it (no `lsp` in that template) and a second write that
    /// changes `share` and adds `lsp`; then the user changes `snapshot`. Returns the second
    /// write and the record before it.
    fn two_writes_then_an_edit(env: &mut Env) -> (SetupResult, ManagedArtifactRecord) {
        env.ship_template(|template| {
            template.shift_remove("lsp");
        });
        env.write_config(&json!({"share": "DUMMY-USER-SHARE-1a"}));
        env.apply();
        let before = env.record();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
            template.insert("lsp".into(), real_template()["lsp"].clone());
        });
        let second = env.apply();
        let mut edited = env.read_config();
        edited["snapshot"] = json!(false);
        env.write_config(&edited);
        (second, before)
    }

    pub(super) fn assert_knows_nothing_per_path(
        record: &ManagedArtifactRecord,
        snapshot: &ManagedArtifactRecord,
    ) {
        assert_eq!(record.owned_values, None, "{record:?}");
        assert!(record.replaced.is_empty(), "{record:?}");
        assert!(record.origin_unknown.is_empty(), "{record:?}");
        assert_eq!(record.hash, snapshot.hash);
    }

    #[test]
    fn a_rollback_that_keeps_the_file_after_the_state_was_written_knows_nothing_per_path() {
        let mut env = Env::new("kept-after-state");
        let (second, snapshot) = two_writes_then_an_edit(&mut env);
        crash_and_recover(
            &env,
            &second,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        assert_eq!(env.read_config()["share"], "auto", "the file is kept");
        assert_knows_nothing_per_path(&env.record(), &snapshot);
        // The rollback run again (stopped before it finished) puts the same bytes back.
        let text = env.record_text(&ArtifactId::OpenCodeConfig);
        let path = manifest_path(&second.transaction_id);
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        manifest["transaction_status"] = json!("rolling_back");
        fs::write(&path, manifest.to_string()).unwrap();
        let _ = apply_setup(vec![SURFACE.to_string()], false, None, None);
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), text);
        // An explicit Undo while the file is still changed is refused before anything changes.
        let retry =
            rollback_setup_transaction(second.transaction_id.clone(), false).expect("retry");
        assert!(!retry.success);
        assert!(
            retry.message.contains("Rollback preflight failed"),
            "{}",
            retry.message
        );
        assert_eq!(env.record_text(&ArtifactId::OpenCodeConfig), text);
    }

    #[test]
    fn an_undo_after_a_stripped_rollback_gives_back_nothing_the_current_record_does_not_know() {
        let mut env = Env::new("undo-after-strip");
        let (second, snapshot) = two_writes_then_an_edit(&mut env);
        crash_and_recover(
            &env,
            &second,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        assert_knows_nothing_per_path(&env.record(), &snapshot);
        // The user takes the edit back; an explicit Undo now restores the first write's file.
        let mut reverted = env.read_config();
        reverted["snapshot"] = json!(true);
        env.write_config(&reverted);
        let undone =
            rollback_setup_transaction(second.transaction_id.clone(), false).expect("undo");
        assert!(undone.success, "{}", undone.message);
        assert_eq!(env.read_config()["share"], "disabled");
        env.assert_invariant();
        assert_knows_nothing_per_path(&env.record(), &snapshot);
        // The next write that changes `share` records no app value as the user's.
        env.ship_template(|template| {
            template.insert("share".into(), json!("manual"));
        });
        env.apply();
        let record = env.record();
        assert_eq!(
            record.owned_values.clone().unwrap()["share"],
            digest(&json!("manual"))
        );
        assert!(record.origin_unknown.contains("share"));
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
    }

    #[test]
    fn a_rollback_that_keeps_the_file_before_the_state_was_written_knows_nothing_per_path() {
        let mut env = Env::new("kept-before-state");
        let (second, snapshot) = two_writes_then_an_edit(&mut env);
        crash_and_recover(
            &env,
            &second,
            Crash::BeforeStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        assert_knows_nothing_per_path(&env.record(), &snapshot);
    }

    #[test]
    fn a_rollback_of_a_write_left_in_flight_knows_nothing_per_path() {
        let mut env = Env::new("kept-in-flight");
        let (second, snapshot) = two_writes_then_an_edit(&mut env);
        crash_and_recover(
            &env,
            &second,
            Crash::FileWriteInFlight,
            &ArtifactId::OpenCodeConfig,
        );
        assert_knows_nothing_per_path(&env.record(), &snapshot);
    }

    #[test]
    fn the_next_write_after_a_kept_rollback_records_no_app_value_as_the_users() {
        let mut env = Env::new("kept-next-write");
        let (second, _) = two_writes_then_an_edit(&mut env);
        crash_and_recover(
            &env,
            &second,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        // The planner writes only once the file is what the record describes: the first write.
        let mut matched = env.read_config();
        matched["share"] = json!("disabled");
        matched["snapshot"] = json!(true);
        matched.as_object_mut().unwrap().shift_remove("lsp");
        env.write_config(&matched);
        env.apply();
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        assert_eq!(owned["share"], digest(&json!("auto")));
        assert!(record.origin_unknown.contains("share"));
        assert!(owned.contains_key("lsp") && !record.origin_unknown.contains("lsp"));
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
    }

    #[test]
    fn a_rollback_that_keeps_tui_json_knows_nothing_per_path() {
        let mut env = Env::new("kept-tui");
        let tui = env.home.join(".config/opencode/tui.json");
        fs::create_dir_all(tui.parent().unwrap()).unwrap();
        fs::write(&tui, "{\"theme\": \"dark\"}\n").unwrap();
        env.write_config(&json!({}));
        env.apply();
        let snapshot = env.record_of(&ArtifactId::OpenCodeTui).unwrap();
        assert!(!snapshot.replaced.is_empty());
        // A bundle whose tui.json changes a managed key: the next apply writes the file.
        env.ship_template(|_| {});
        let template = env.base.join("bundle/templates/tui.json");
        let mut text: Value =
            serde_json::from_str(&fs::read_to_string(&template).unwrap()).unwrap();
        text["diff_style"] = json!("stacked");
        fs::write(
            &template,
            serde_json::to_string_pretty(&text).unwrap() + "\n",
        )
        .unwrap();
        let second = env.apply();
        let mut edited: Value = serde_json::from_str(&fs::read_to_string(&tui).unwrap()).unwrap();
        edited["mouse"] = json!(false);
        fs::write(&tui, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
        crash_and_recover(
            &env,
            &second,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeTui,
        );
        assert_knows_nothing_per_path(&env.record_of(&ArtifactId::OpenCodeTui).unwrap(), &snapshot);
    }

    #[test]
    fn a_rollback_that_keeps_the_file_of_the_first_write_leaves_no_record() {
        let env = Env::new("undo-kept-first");
        // Another surface first, so the snapshot is a state without the record.
        env.apply_surfaces(&["open_code_rules"]);
        env.write_config(&json!({"share": "DUMMY-USER-SHARE-2b"}));
        let first = env.apply();
        let mut edited = env.read_config();
        edited["snapshot"] = json!(false);
        env.write_config(&edited);
        crash_and_recover(
            &env,
            &first,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        assert!(env.record_of(&ArtifactId::OpenCodeConfig).is_none());
        assert_eq!(env.read_config()["share"], "disabled");
    }

    #[test]
    fn an_explicit_undo_refuses_a_file_changed_since_the_apply() {
        let env = Env::new("undo-refused");
        env.write_config(&json!({"share": "DUMMY-USER-SHARE-3c"}));
        let first = env.apply();
        let recorded = env.state_text();
        let mut edited = env.read_config();
        edited["snapshot"] = json!(false);
        env.write_config(&edited);
        let bytes = fs::read(env.config()).unwrap();
        let rolled = rollback_setup_transaction(first.transaction_id.clone(), false).expect("undo");
        assert!(!rolled.success);
        assert!(
            rolled.message.contains("Rollback preflight failed"),
            "{}",
            rolled.message
        );
        assert_eq!(env.state_text(), recorded);
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
    }
}

/// Finding the backup a transaction made of `opencode.json`, through real applies against a temp
/// HOME: the earlier object or nothing, and never a new file or folder.
mod backup_lookup {
    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};

    use super::replaced_values::Env;
    use crate::artifact_registry::ArtifactId;
    use crate::managed_state::opencode_removal::transaction_backup_object;

    fn users_config() -> Value {
        json!({
            "share": "manual",
            "mcp": {"playwright": {"type": "local", "environment": {"TOKEN": "DUMMY-SECRET-a1"}}},
            "provider": {"mine": {"options": {"apiKey": "DUMMY-KEY-b2"}}},
        })
    }

    fn lookup(env: &Env, id: &str) -> Option<serde_json::Map<String, Value>> {
        transaction_backup_object(&env.ws, &env.home, &ArtifactId::OpenCodeConfig, id)
    }

    fn folder(id: &str) -> PathBuf {
        crate::commands::backups::backup_root()
            .unwrap()
            .join("setup")
            .join(id)
    }

    /// Changes the manifest of transaction `id` in place (its mode stays the owner's).
    fn edit_manifest(id: &str, edit: impl FnOnce(&mut Value)) {
        let path = folder(id).join("manifest.json");
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        edit(&mut manifest);
        fs::write(&path, serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
    }

    fn operation(manifest: &mut Value) -> &mut Value {
        let artifact = serde_json::to_value(ArtifactId::OpenCodeConfig).unwrap();
        manifest["operations"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|op| op["artifact"] == artifact)
            .expect("operation of opencode.json")
    }

    fn backup_file(id: &str) -> PathBuf {
        let mut rel = None;
        edit_manifest(id, |manifest| {
            rel = operation(manifest)["backup_rel"]
                .as_str()
                .map(str::to_string);
        });
        folder(id).join(rel.expect("backup_rel"))
    }

    /// A first write over the user's file; its transaction id.
    fn write_over_users_file(env: &Env) -> String {
        env.write_config(&users_config());
        env.apply().transaction_id
    }

    fn listing(root: &Path) -> Vec<(PathBuf, bool)> {
        fn walk(dir: &Path, out: &mut Vec<(PathBuf, bool)>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let is_dir = entry.file_type().is_ok_and(|kind| kind.is_dir());
                out.push((path.clone(), is_dir));
                if is_dir {
                    walk(&path, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(root, &mut out);
        out.sort();
        out
    }

    #[test]
    fn the_backup_of_a_real_write_resolves_to_the_earlier_object() {
        let mut env = Env::new("lookup-real");
        let first = write_over_users_file(&env);
        let expected = users_config().as_object().unwrap().clone();
        assert_eq!(lookup(&env, &first), Some(expected.clone()));
        // A later write leaves the first transaction's backup as it was.
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        let second = env.apply().transaction_id;
        assert_ne!(second, first);
        assert_eq!(lookup(&env, &first), Some(expected));
        assert_eq!(
            lookup(&env, &second).and_then(|config| config.get("share").cloned()),
            Some(json!("disabled"))
        );
    }

    #[test]
    fn a_malformed_transaction_id_gives_nothing() {
        let env = Env::new("lookup-id");
        let id = write_over_users_file(&env);
        for malformed in [
            "",
            "abc",
            "12a",
            "../1",
            &format!("{id}/.."),
            &format!("../setup/{id}"),
            &"1".repeat(65),
        ] {
            assert_eq!(lookup(&env, malformed), None, "{malformed}");
        }
    }

    #[test]
    fn a_folder_that_is_gone_gives_nothing() {
        let env = Env::new("lookup-gone");
        let id = write_over_users_file(&env);
        fs::remove_dir_all(folder(&id)).unwrap();
        assert_eq!(lookup(&env, &id), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_transaction_folder_gives_nothing() {
        let env = Env::new("lookup-linked");
        let id = write_over_users_file(&env);
        let moved = env.base.join("elsewhere");
        fs::rename(folder(&id), &moved).unwrap();
        std::os::unix::fs::symlink(&moved, folder(&id)).unwrap();
        assert!(fs::read(folder(&id).join("manifest.json")).is_ok());
        assert_eq!(lookup(&env, &id), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_setup_folder_gives_nothing() {
        let env = Env::new("lookup-linked-setup");
        let id = write_over_users_file(&env);
        let setup = folder(&id).parent().unwrap().to_path_buf();
        let moved = setup.with_file_name("setup-moved");
        fs::rename(&setup, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &setup).unwrap();
        assert!(fs::read(folder(&id).join("manifest.json")).is_ok());
        assert_eq!(lookup(&env, &id), None);
    }

    #[cfg(unix)]
    #[test]
    fn an_untrusted_transaction_folder_gives_nothing() {
        use std::os::unix::fs::PermissionsExt;
        let env = Env::new("lookup-untrusted");
        let id = write_over_users_file(&env);
        let mode = fs::metadata(folder(&id)).unwrap().permissions().mode();
        fs::set_permissions(folder(&id), fs::Permissions::from_mode(0o777)).unwrap();
        let found = lookup(&env, &id);
        fs::set_permissions(folder(&id), fs::Permissions::from_mode(mode)).unwrap();
        assert_eq!(found, None);
    }

    #[test]
    fn a_manifest_of_another_workspace_gives_nothing() {
        let env = Env::new("lookup-workspace");
        let id = write_over_users_file(&env);
        let other = env.base.join("other-workspace");
        fs::create_dir_all(&other).unwrap();
        edit_manifest(&id, |manifest| {
            manifest["workspace_key"] = json!(other.to_string_lossy());
        });
        assert_eq!(lookup(&env, &id), None);
    }

    #[test]
    fn a_manifest_without_a_workspace_key_gives_nothing() {
        let env = Env::new("lookup-no-workspace");
        let id = write_over_users_file(&env);
        edit_manifest(&id, |manifest| {
            manifest.as_object_mut().unwrap().remove("workspace_key");
        });
        assert_eq!(lookup(&env, &id), None);
    }

    #[test]
    fn a_manifest_with_a_status_this_version_does_not_know_still_resolves() {
        let env = Env::new("lookup-status");
        let id = write_over_users_file(&env);
        edit_manifest(&id, |manifest| {
            manifest["transaction_status"] = json!("a_status_of_a_later_version");
        });
        assert_eq!(
            lookup(&env, &id),
            Some(users_config().as_object().unwrap().clone())
        );
    }

    #[test]
    fn a_manifest_over_the_size_bound_gives_nothing() {
        let env = Env::new("lookup-manifest-bound");
        let id = write_over_users_file(&env);
        let bound = crate::managed_state::opencode_removal::MAX_MANIFEST_BYTES as usize;
        edit_manifest(&id, |manifest| {
            manifest["padding"] = json!("x".repeat(bound));
        });
        assert_eq!(lookup(&env, &id), None);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_manifest_gives_nothing() {
        let env = Env::new("lookup-linked-manifest");
        let id = write_over_users_file(&env);
        let manifest = folder(&id).join("manifest.json");
        let moved = folder(&id).join("manifest-moved.json");
        fs::rename(&manifest, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &manifest).unwrap();
        assert!(fs::read(&manifest).is_ok());
        assert_eq!(lookup(&env, &id), None);
    }

    #[test]
    fn a_manifest_with_two_operations_for_the_file_gives_nothing() {
        // The app never writes two (the rollback refuses such a manifest), so one that has them
        // was edited: neither can be told to be the backup the record points to.
        let env = Env::new("lookup-two-ops");
        let id = write_over_users_file(&env);
        edit_manifest(&id, |manifest| {
            let copy = operation(manifest).clone();
            manifest["operations"].as_array_mut().unwrap().push(copy);
        });
        assert_eq!(lookup(&env, &id), None);
    }

    #[test]
    fn the_backup_of_a_real_write_of_tui_json_resolves_to_the_earlier_object() {
        let env = Env::new("lookup-tui");
        let tui = env.home.join(".config/opencode/tui.json");
        fs::create_dir_all(tui.parent().unwrap()).unwrap();
        fs::write(&tui, "{\n  \"theme\": \"dark\",\n  \"keybinds\": {}\n}\n").unwrap();
        let id = env.apply().transaction_id;
        assert_eq!(
            transaction_backup_object(&env.ws, &env.home, &ArtifactId::OpenCodeTui, &id),
            Some(
                json!({"theme": "dark", "keybinds": {}})
                    .as_object()
                    .unwrap()
                    .clone()
            )
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_backup_through_a_linked_folder_inside_the_transaction_gives_nothing() {
        let env = Env::new("lookup-linked-dir");
        let id = write_over_users_file(&env);
        let backup = backup_file(&id);
        let real = folder(&id).join("artifacts/real");
        fs::create_dir_all(&real).unwrap();
        fs::copy(&backup, real.join("opencode-config")).unwrap();
        std::os::unix::fs::symlink(&real, folder(&id).join("artifacts/linkdir")).unwrap();
        edit_manifest(&id, |manifest| {
            operation(manifest)["backup_rel"] = json!("artifacts/linkdir/opencode-config");
        });
        assert!(fs::read(folder(&id).join("artifacts/linkdir/opencode-config")).is_ok());
        assert_eq!(lookup(&env, &id), None);
        edit_manifest(&id, |manifest| {
            operation(manifest)["backup_rel"] = json!("artifacts/real/opencode-config");
        });
        assert!(
            lookup(&env, &id).is_some(),
            "the same file through no link resolves"
        );
    }

    #[test]
    fn a_manifest_without_an_operation_for_the_file_gives_nothing() {
        let env = Env::new("lookup-no-op");
        let id = write_over_users_file(&env);
        let artifact = serde_json::to_value(ArtifactId::OpenCodeConfig).unwrap();
        edit_manifest(&id, |manifest| {
            manifest["operations"]
                .as_array_mut()
                .unwrap()
                .retain(|op| op["artifact"] != artifact);
        });
        assert_eq!(lookup(&env, &id), None);
    }

    #[test]
    fn a_write_that_created_tui_json_has_no_backup_to_give() {
        let env = Env::new("lookup-created-tui");
        let id = write_over_users_file(&env);
        assert_eq!(
            transaction_backup_object(&env.ws, &env.home, &ArtifactId::OpenCodeTui, &id),
            None
        );
    }

    #[test]
    fn a_write_that_created_the_file_has_no_backup_to_give() {
        let env = Env::new("lookup-created");
        let id = env.apply().transaction_id;
        let mut rel = Some(String::new());
        edit_manifest(&id, |manifest| {
            rel = operation(manifest)["backup_rel"]
                .as_str()
                .map(str::to_string);
        });
        assert_eq!(rel, None, "the write created opencode.json");
        assert_eq!(lookup(&env, &id), None);
    }

    #[test]
    fn a_backup_path_that_is_not_plain_gives_nothing() {
        let env = Env::new("lookup-rel");
        let id = write_over_users_file(&env);
        let backup = backup_file(&id);
        let rel = backup
            .strip_prefix(folder(&id))
            .unwrap()
            .to_string_lossy()
            .into_owned();
        for unsafe_rel in [
            backup.to_string_lossy().into_owned(),
            format!("artifacts/../{rel}"),
            format!("./{rel}"),
            String::new(),
        ] {
            edit_manifest(&id, |manifest| {
                operation(manifest)["backup_rel"] = json!(unsafe_rel);
            });
            assert_eq!(lookup(&env, &id), None, "{unsafe_rel}");
        }
        edit_manifest(&id, |manifest| {
            operation(manifest)["backup_rel"] = json!(rel);
        });
        assert!(lookup(&env, &id).is_some(), "the plain path still resolves");
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_backup_gives_nothing() {
        let env = Env::new("lookup-linked-backup");
        let id = write_over_users_file(&env);
        let backup = backup_file(&id);
        let copy = backup.with_file_name("copy");
        fs::rename(&backup, &copy).unwrap();
        std::os::unix::fs::symlink(&copy, &backup).unwrap();
        assert!(fs::read(&backup).is_ok());
        assert_eq!(lookup(&env, &id), None);
    }

    /// Writes `content` over the backup of a real write; what the lookup then gives.
    fn lookup_with_backup(label: &str, content: &str) -> Option<serde_json::Map<String, Value>> {
        let env = Env::new(label);
        let id = write_over_users_file(&env);
        let backup = backup_file(&id);
        assert!(lookup(&env, &id).is_some());
        fs::write(&backup, content).unwrap();
        lookup(&env, &id)
    }

    #[test]
    fn a_backup_that_is_not_strict_json_gives_nothing() {
        for content in [
            "{\n  // DUMMY-COMMENT-c3\n  \"share\": \"manual\"\n}\n",
            "{\"share\": \"manual\",}",
        ] {
            assert_eq!(
                lookup_with_backup("lookup-jsonc", content),
                None,
                "{content}"
            );
        }
    }

    #[test]
    fn a_backup_that_is_not_an_object_gives_nothing() {
        for content in ["[\"DUMMY-ARRAY-d4\"]", "\"DUMMY-STRING-e5\""] {
            assert_eq!(
                lookup_with_backup("lookup-not-object", content),
                None,
                "{content}"
            );
        }
    }

    #[test]
    fn a_backup_over_the_size_bound_gives_nothing() {
        let bound = crate::light_mcp::MAX_MCP_FILE_BYTES as usize;
        let fill = |len: usize| format!("{{\"share\": \"{}\"}}", "x".repeat(len));
        let at_bound = fill(bound - "{\"share\": \"\"}".len());
        assert_eq!(at_bound.len(), bound);
        assert!(lookup_with_backup("lookup-at-bound", &at_bound).is_some());
        assert_eq!(lookup_with_backup("lookup-over-bound", &fill(bound)), None);
    }

    #[test]
    fn a_manifest_of_an_unknown_schema_still_resolves() {
        let env = Env::new("lookup-schema");
        let id = write_over_users_file(&env);
        edit_manifest(&id, |manifest| {
            manifest["schema_version"] = json!(999);
            manifest["a_future_field"] = json!({"x": 1});
            let operations = manifest["operations"].as_array_mut().unwrap();
            operations.insert(
                0,
                json!({"artifact": {"FutureArtifact": "x"}, "kind": "later"}),
            );
        });
        assert_eq!(
            lookup(&env, &id),
            Some(users_config().as_object().unwrap().clone())
        );
    }

    #[test]
    fn a_lookup_creates_no_file_and_no_folder() {
        let env = Env::new("lookup-creates");
        let id = write_over_users_file(&env);
        let before = listing(&env.base);
        assert!(lookup(&env, &id).is_some());
        assert_eq!(lookup(&env, "1"), None);
        assert_eq!(lookup(&env, "abc"), None);
        assert_eq!(listing(&env.base), before);

        // No backup root at all: still nothing is created.
        let missing = env.base.join("nothing-here").join("backups");
        unsafe { std::env::set_var("RIGGVERK_BACKUP_DIR", &missing) };
        assert_eq!(lookup(&env, &id), None);
        assert_eq!(listing(&env.base), before);
        assert!(!missing.exists() && !missing.parent().unwrap().exists());
    }
}

/// Turning the OpenCode target off: the next reviewed Update takes the app's values out of
/// `opencode.json` and `tui.json`, through real previews and applies against a temp HOME.
mod removal {
    use std::fs;
    use std::path::PathBuf;

    use serde_json::{json, Value};

    use super::replaced_values::at;
    use super::replaced_values::Env;
    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{apply_setup, preview_setup, SetupResult};
    use crate::setup_lifecycle::{OperationKind, SetupPlan, SetupSurfaceId};

    const SURFACE: &str = "open_code_config";
    const TARGET: &str = "opencode_config";

    pub(super) fn set_target(on: bool) {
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

    pub(super) fn set_harness(on: bool) {
        use crate::agent_targets::HarnessId;
        let mut settings = crate::settings::load();
        settings
            .enabled_harness_ids
            .retain(|id| *id != HarnessId::OpenCode);
        if on {
            settings.enabled_harness_ids.push(HarnessId::OpenCode);
        }
        crate::settings::save_with_revision_check(settings, None).expect("settings");
    }

    pub(super) fn tui(env: &Env) -> PathBuf {
        env.home.join(".config/opencode/tui.json")
    }

    pub(super) fn sidecar(env: &Env) -> PathBuf {
        crate::commands::cursor_profile::default_playwright_mcp_config_path(&env.home)
    }

    pub(super) fn preview() -> SetupPlan {
        preview_setup(vec![SURFACE.to_string()]).expect("preview")
    }

    /// The review lines of the surface, in order.
    pub(super) fn review(plan: &SetupPlan) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for op in plan
            .operations
            .iter()
            .filter(|op| op.surface == SetupSurfaceId::OpenCodeConfig)
        {
            for line in &op.details {
                if !lines.contains(line) {
                    lines.push(line.clone());
                }
            }
        }
        lines
    }

    pub(super) fn planned(env: &Env) -> Vec<crate::setup_transaction::PlannedArtifact> {
        crate::setup_transaction::plan_artifacts_for_surfaces(
            &[SetupSurfaceId::OpenCodeConfig],
            &env.ws,
            &env.home,
        )
        .expect("plan")
    }

    fn kind_of(env: &Env, artifact: &ArtifactId) -> OperationKind {
        planned(env)
            .into_iter()
            .find(|p| p.artifact == *artifact)
            .expect("planned")
            .kind
    }

    /// `config` with the value at a managed path (`agent.plan.permission`) set.
    pub(super) fn set_at(config: &mut Value, path: &str, value: Value) {
        let parts: Vec<&str> = if let Some(rest) = path.strip_prefix("agent.") {
            let (name, field) = rest.split_once('.').unwrap();
            vec!["agent", name, field]
        } else if let Some(server) = path.strip_prefix("mcp.") {
            vec!["mcp", server]
        } else {
            vec![path]
        };
        let mut target = config;
        for part in &parts[..parts.len() - 1] {
            target = target.get_mut(*part).expect("parent");
        }
        target[parts[parts.len() - 1]] = value;
    }

    pub(super) const TEMPLATE_PATHS: [&str; 11] = [
        "agent.explore.permission",
        "agent.plan.permission",
        "autoupdate",
        "compaction",
        "default_agent",
        "lsp",
        "mcp.playwright",
        "permission",
        "share",
        "snapshot",
        "watcher",
    ];

    pub(super) const TUI_KEYS: [&str; 5] = [
        "diff_style",
        "leader_timeout",
        "mouse",
        "scroll_acceleration",
        "theme",
    ];

    pub(super) fn removed_line(file: &str, path: &str) -> String {
        if path == "permission" || path.ends_with(".permission") {
            format!("~ {file} {path} (removed; OpenCode's own default rules apply)")
        } else {
            format!("~ {file} {path} (removed)")
        }
    }

    pub(super) fn restored_line(path: &str) -> String {
        if path == "permission" || path.ends_with(".permission") {
            format!("~ opencode.json {path} (restored: your earlier rules)")
        } else {
            format!("~ opencode.json {path} (restored: your earlier value)")
        }
    }

    /// A user's file with their own `share`, `permission` and Playwright entry, a server and a
    /// provider of theirs, each with a distinctive dummy string.
    pub(super) fn users_config() -> Value {
        json!({
            "share": "manual",
            "permission": {"bash": {"*": "allow", "rm DUMMY-RULE-5a1": "deny"}},
            "mcp": {
                "playwright": {"type": "local", "environment": {"TOKEN": "DUMMY-TOKEN-6b2"}},
                "theirs": {"type": "remote", "url": "https://example.invalid/DUMMY-URL-7c3"},
            },
            "provider": {"mine": {"options": {"apiKey": "DUMMY-KEY-8d4"}}},
            "agent": {"mine": {"description": "DUMMY-AGENT-9e5"}},
        })
    }

    pub(super) const DUMMIES: [&str; 5] = [
        "DUMMY-RULE-5a1",
        "DUMMY-TOKEN-6b2",
        "DUMMY-URL-7c3",
        "DUMMY-KEY-8d4",
        "DUMMY-AGENT-9e5",
    ];

    #[test]
    fn schema_survives_real_install_and_removal() {
        let env = Env::new("schema-survives");
        env.write_config(&json!({"user": "keep"}));
        env.apply();
        for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
            let record = env.record_of(&artifact).unwrap();
            assert!(!record.owned_values.unwrap().contains_key("$schema"));
            assert!(!record.replaced.contains_key("$schema"));
            assert!(!record.origin_unknown.contains("$schema"));
        }
        set_target(false);
        assert!(review(&preview())
            .iter()
            .all(|line| !line.contains("$schema")));
        env.apply();
        let config: Value = serde_json::from_slice(&fs::read(env.config()).unwrap()).unwrap();
        let tui: Value = serde_json::from_slice(&fs::read(tui(&env)).unwrap()).unwrap();
        assert_eq!(config.as_object().unwrap().len(), 2);
        assert_eq!(config["user"], "keep");
        assert!(config["$schema"].is_string());
        assert_eq!(tui.as_object().unwrap().len(), 1);
        assert!(tui["$schema"].is_string());
    }

    /// A known limit: a `$schema` of the user's own is written over like any managed key, and since
    /// the record never lists the path, turning the target off does not put the user's value back.
    #[test]
    fn a_users_own_schema_is_written_over_and_not_put_back() {
        let env = Env::new("schema-of-the-users");
        env.write_config(&json!({"$schema": "https://example.invalid/mine.json", "user": "keep"}));
        env.apply();
        let config: Value = serde_json::from_slice(&fs::read(env.config()).unwrap()).unwrap();
        assert_eq!(config["$schema"], "https://opencode.ai/config.json");
        let record = env.record_of(&ArtifactId::OpenCodeConfig).unwrap();
        assert!(!record.replaced.contains_key("$schema"));
        set_target(false);
        assert!(review(&preview())
            .iter()
            .all(|line| !line.contains("$schema")));
        env.apply();
        let config: Value = serde_json::from_slice(&fs::read(env.config()).unwrap()).unwrap();
        assert_eq!(config["$schema"], "https://opencode.ai/config.json");
        assert_eq!(config["user"], "keep");
    }

    #[test]
    fn undo_removal_after_schema_rewrite_and_reordering() {
        for reorder in [false, true] {
            let env = Env::new(if reorder {
                "schema-reorder"
            } else {
                "schema-rewrite"
            });
            env.write_config(&json!({"user": "keep"}));
            env.apply();
            let installed = (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap(),
            );
            set_target(false);
            let removal = env.apply();
            let bytes = fs::read(env.config()).unwrap();
            if reorder {
                let mut object: serde_json::Map<String, Value> =
                    serde_json::from_slice(&bytes).unwrap();
                let schema = object.shift_remove("$schema").unwrap();
                let mut reordered = serde_json::Map::new();
                reordered.insert("$schema".to_string(), schema);
                reordered.extend(object);
                fs::write(env.config(), serde_json::to_vec_pretty(&reordered).unwrap()).unwrap();
            } else {
                fs::write(env.config(), bytes).unwrap();
            }
            let rolled = undo(&removal);
            assert!(rolled.success, "reorder={reorder}: {}", rolled.message);
            let config: Value = serde_json::from_slice(&fs::read(env.config()).unwrap()).unwrap();
            let expected: Value = serde_json::from_slice(&installed.0).unwrap();
            assert_eq!(config, expected);
            assert_eq!(fs::read(tui(&env)).unwrap(), installed.1);
        }
    }

    #[test]
    fn old_schema_ownership_is_ignored_during_removal() {
        let env = Env::new("old-schema-removal");
        env.apply();
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        for (artifact, path) in [
            (ArtifactId::OpenCodeConfig, env.config()),
            (ArtifactId::OpenCodeTui, tui(&env)),
        ] {
            let file: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            let record = state
                .artifacts
                .iter_mut()
                .find(|record| {
                    record.identity == crate::managed_state::artifact_identity(&artifact)
                })
                .unwrap();
            record.owned_values.as_mut().unwrap().insert(
                "$schema".into(),
                crate::claude_settings::value_digest(&file["$schema"]),
            );
        }
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        set_target(false);
        assert!(review(&preview())
            .iter()
            .all(|line| !line.contains("$schema")));
        env.apply();
        for path in [env.config(), tui(&env)] {
            let file: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
            assert!(file["$schema"].is_string());
        }
    }

    #[test]
    fn old_schema_ownership_alone_does_not_retire() {
        let env = Env::new("old-schema-only");
        env.write_config(&json!({"user": "keep"}));
        env.apply();
        let config = env.read_config();
        env.write_config(&json!({"$schema": config["$schema"], "user": "keep"}));
        let tui_path = tui(&env);
        let tui_value: Value = serde_json::from_slice(&fs::read(&tui_path).unwrap()).unwrap();
        fs::write(
            &tui_path,
            serde_json::to_vec(&json!({"$schema": tui_value["$schema"]})).unwrap(),
        )
        .unwrap();
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        for record in &mut state.artifacts {
            if [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui]
                .iter()
                .any(|a| record.identity == crate::managed_state::artifact_identity(a))
            {
                record
                    .owned_values
                    .as_mut()
                    .unwrap()
                    .insert("$schema".into(), "old".into());
            }
        }
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        set_target(false);
        assert!(review(&preview()).is_empty());
        for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
            assert_eq!(kind_of(&env, &artifact), OperationKind::NoChange);
        }
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
        let detail = status_detail(&env);
        assert!(
            !detail.contains("stay")
                && !detail.contains("taken out")
                && !detail.contains("$schema"),
            "{detail}"
        );
    }

    #[test]
    fn target_off_after_a_fresh_install_reviews_one_line_per_value_the_app_added() {
        let env = Env::new("off-fresh-review");
        env.apply();
        let before = (
            fs::read(env.config()).unwrap(),
            fs::read(tui(&env)).unwrap(),
        );
        set_target(false);
        let plan = preview();
        let mut expected: Vec<String> = TEMPLATE_PATHS
            .iter()
            .map(|path| removed_line("opencode.json", path))
            .collect();
        expected.extend(TUI_KEYS.iter().map(|key| removed_line("tui.json", key)));
        assert_eq!(review(&plan), expected);
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        assert!(!sidecar(&env).exists());
        // A preview writes nothing.
        assert_eq!(
            (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap(),
            ),
            before
        );
    }

    #[test]
    fn target_off_after_a_write_over_the_users_values_reviews_them_as_restored() {
        let env = Env::new("off-users-review");
        env.write_config(&users_config());
        env.apply();
        set_target(false);
        let plan = preview();
        let lines = review(&plan);
        for path in ["mcp.playwright", "permission", "share"] {
            assert!(lines.contains(&restored_line(path)), "{path}: {lines:?}");
        }
        for path in TEMPLATE_PATHS
            .iter()
            .filter(|path| !["mcp.playwright", "permission", "share"].contains(path))
        {
            assert!(
                lines.contains(&removed_line("opencode.json", path)),
                "{path}: {lines:?}"
            );
        }
        let text = serde_json::to_string(&plan).unwrap();
        for dummy in DUMMIES {
            assert!(!text.contains(dummy), "{dummy} in the plan");
        }
    }

    #[test]
    fn a_value_the_user_changed_has_no_line_and_alone_does_not_retire() {
        let env = Env::new("off-changed");
        env.apply();
        let mut config = env.read_config();
        config["share"] = json!("manual");
        env.write_config(&config);
        set_target(false);
        let lines = review(&preview());
        assert!(
            !lines.iter().any(|line| line.contains(" share ")),
            "{lines:?}"
        );
        assert!(lines.contains(&removed_line("opencode.json", "snapshot")));

        // Every value of the app changed: nothing is left to take out, nothing retires.
        for path in TEMPLATE_PATHS {
            set_at(&mut config, path, json!("mine"));
        }
        env.write_config(&config);
        let mut tui_config: Value =
            serde_json::from_str(&fs::read_to_string(tui(&env)).unwrap()).unwrap();
        for key in TUI_KEYS {
            tui_config[key] = json!("mine");
        }
        fs::write(
            tui(&env),
            serde_json::to_string_pretty(&tui_config).unwrap(),
        )
        .unwrap();
        let plan = preview();
        assert!(plan.operations.is_empty(), "{:?}", plan.operations);
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
    }

    #[test]
    fn a_reordered_permission_block_counts_as_changed() {
        let env = Env::new("off-reordered");
        env.apply();
        let mut config = env.read_config();
        let reordered: serde_json::Map<String, Value> = config["permission"]
            .as_object()
            .unwrap()
            .iter()
            .rev()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert!(reordered.len() > 1);
        config["permission"] = Value::Object(reordered);
        env.write_config(&config);
        set_target(false);
        let lines = review(&preview());
        // The global block stays, and so do the agents' blocks that close what it opens.
        assert!(
            !lines
                .iter()
                .any(|line| line.starts_with('~') && line.contains("permission ")),
            "{lines:?}"
        );
        assert_eq!(
            lines
                .iter()
                .filter(|line| line.starts_with("= opencode.json "))
                .collect::<Vec<_>>(),
            left_rules_lines(),
            "{lines:?}"
        );
        assert!(lines.contains(&removed_line("opencode.json", "share")));
    }

    /// The lines of a removal that leaves the global permission block and the agents' blocks.
    pub(super) fn left_rules_lines() -> [&'static str; 3] {
        [
            "= opencode.json agent.explore.permission (left in place while the global permission block stays)",
            "= opencode.json agent.plan.permission (left in place while the global permission block stays)",
            "= opencode.json permission (edited or not the app's: left in place)",
        ]
    }

    /// A first write over the user's `share`; its transaction id.
    pub(super) fn write_over_users_share(env: &Env) -> String {
        env.write_config(&json!({"share": "manual"}));
        env.apply().transaction_id
    }

    #[test]
    fn an_earlier_value_that_cannot_be_proven_is_left_with_no_line() {
        for case in ["folder gone", "backup changed", "path missing"] {
            let env = Env::new("off-unproven");
            let id = write_over_users_share(&env);
            let backup = env.backup(&id);
            match case {
                "folder gone" => {
                    fs::remove_dir_all(backup.parent().unwrap().parent().unwrap()).unwrap()
                }
                "backup changed" => fs::write(&backup, r#"{"share": "auto"}"#).unwrap(),
                _ => fs::write(&backup, r#"{"snapshot": true}"#).unwrap(),
            }
            set_target(false);
            let lines = review(&preview());
            assert!(
                !lines.iter().any(|line| line.contains(" share ")),
                "{case}: {lines:?}"
            );
            assert!(
                lines.contains(&removed_line("opencode.json", "snapshot")),
                "{case}"
            );
        }
    }

    #[test]
    fn a_record_without_per_path_fields_takes_out_only_an_unchanged_playwright_entry() {
        let only_playwright = vec![removed_line("opencode.json", "mcp.playwright")];
        // The record's hash is the file's managed projection; this version renders another
        // entry (a newer Playwright MCP), so only the hash proves it.
        let env = Env::new("off-older-hash");
        env.apply();
        env.make_records_older();
        unsafe { std::env::set_var("PLAYWRIGHT_MCP_VERSION", "0.0.1-other") };
        set_target(false);
        assert_eq!(review(&preview()), only_playwright);
        drop(env);

        // The hash no longer holds, but the entry is the one this version renders.
        let env = Env::new("off-older-entry");
        env.apply();
        env.make_records_older();
        let mut config = env.read_config();
        config["share"] = json!("manual");
        env.write_config(&config);
        set_target(false);
        assert_eq!(review(&preview()), only_playwright);
        drop(env);

        // The hash of an older version that also held a default model the file lacks: the
        // planner's gate holds (`opencode_record_holds`), the entry differs from this version's.
        let env = Env::new("off-older-holds");
        env.apply();
        let mut config = env.read_config();
        config["mcp"]["playwright"]["environment"] = json!({"X": "older"});
        env.write_config(&config);
        let mut older = config.clone();
        older["model"] = json!("opencode-go/glm-5.2");
        let hash = crate::setup_fingerprint::opencode_projection_hash_for_tests(&older);
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        for record in &mut state.artifacts {
            record.owned_values = None;
            record.replaced.clear();
            record.origin_unknown.clear();
            if record.identity
                == crate::managed_state::artifact_identity(&ArtifactId::OpenCodeConfig)
            {
                record.hash = hash.clone();
            }
        }
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        set_target(false);
        assert_eq!(review(&preview()), only_playwright);
        drop(env);

        // The entry the user changed, and a hash that does not hold: nothing.
        let env = Env::new("off-older-changed");
        env.apply();
        env.make_records_older();
        let mut config = env.read_config();
        config["mcp"]["playwright"]["environment"] = json!({"X": "mine"});
        config["share"] = json!("manual");
        env.write_config(&config);
        set_target(false);
        assert!(preview().operations.is_empty());
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
    }

    #[test]
    fn no_record_or_an_adopted_one_plans_nothing_and_never_opens_the_file() {
        for adopted in [false, true] {
            let env = Env::new("off-no-record");
            env.apply();
            let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
            for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
                let identity = crate::managed_state::artifact_identity(&artifact);
                if adopted {
                    let record = state
                        .artifacts
                        .iter_mut()
                        .find(|record| record.identity == identity)
                        .unwrap();
                    record.owned_values = Some(Default::default());
                    record.replaced.clear();
                    record.origin_unknown.clear();
                } else {
                    state.artifacts.retain(|record| record.identity != identity);
                }
            }
            crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
            // Files that would be conflicts if they were opened.
            fs::write(env.config(), "{\n  // DUMMY-JSONC-1\n}\n").unwrap();
            fs::write(tui(&env), "{\n  // DUMMY-JSONC-2\n}\n").unwrap();
            set_target(false);
            let plan = preview();
            assert!(
                plan.operations.is_empty(),
                "{adopted}: {:?}",
                plan.operations
            );
            assert!(plan.conflicts.is_empty(), "{adopted}");
            for p in planned(&env) {
                assert_eq!(
                    p.kind,
                    OperationKind::NoChange,
                    "{adopted}: {:?}",
                    p.artifact
                );
            }
        }
    }

    #[test]
    fn with_the_target_off_no_record_form_ever_plans_a_write() {
        let forms = ["none", "adopted", "per-path", "older", "stripped"];
        for form in forms {
            for files in ["installed", "absent"] {
                let env = Env::new("off-table");
                env.write_config(&users_config());
                env.apply();
                let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
                for artifact in [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui] {
                    let identity = crate::managed_state::artifact_identity(&artifact);
                    match form {
                        "none" => state.artifacts.retain(|r| r.identity != identity),
                        "per-path" => {}
                        _ => {
                            let record = state
                                .artifacts
                                .iter_mut()
                                .find(|r| r.identity == identity)
                                .unwrap();
                            record.replaced.clear();
                            record.origin_unknown.clear();
                            record.owned_values = (form == "adopted").then(Default::default);
                            if form == "stripped" {
                                record.hash = crate::stable_digest::bytes(b"stale");
                            }
                        }
                    }
                }
                crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
                if files == "absent" {
                    fs::remove_file(env.config()).unwrap();
                    fs::remove_file(tui(&env)).unwrap();
                    assert!(!sidecar(&env).exists());
                }
                set_target(false);
                let artifacts: Vec<ArtifactId> =
                    planned(&env).into_iter().map(|p| p.artifact).collect();
                assert_eq!(
                    artifacts,
                    [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui],
                    "{form} {files}"
                );
                for p in planned(&env) {
                    let removal = p.kind == OperationKind::Update
                        && p.rules_rewrite.is_some()
                        && p.settings.is_some();
                    assert!(
                        p.kind == OperationKind::NoChange || removal,
                        "{form} {files}: {:?} {:?}",
                        p.artifact,
                        p.kind
                    );
                }
            }
        }
    }

    #[test]
    fn with_the_harness_off_or_unreadable_settings_nothing_is_planned_or_retiring() {
        let env = Env::new("off-harness");
        env.apply();
        set_target(false);
        assert!(crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
        set_harness(false);
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
        for p in planned(&env) {
            assert_eq!(p.kind, OperationKind::NoChange, "{:?}", p.artifact);
        }
        set_harness(true);
        let settings = crate::platform_paths::settings_file_path(
            &crate::platform_paths::PlatformEnv::from_process_env(),
            crate::platform_paths::Platform::current(),
        )
        .unwrap();
        fs::write(&settings, "not json").unwrap();
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
    }

    /// Applies `plan` as the review would, without asserting that it succeeds.
    pub(super) fn apply_plan(plan: SetupPlan) -> SetupResult {
        apply_setup(
            vec![SURFACE.to_string()],
            false,
            plan.plan_fingerprint,
            plan.preview_token,
        )
        .expect("apply")
    }

    #[test]
    fn target_off_after_a_fresh_install_takes_out_everything_the_app_added() {
        let env = Env::new("off-fresh-apply");
        env.apply();
        assert!(!sidecar(&env).exists());
        set_target(false);
        env.apply();
        assert_eq!(
            env.read_config(),
            json!({"$schema": "https://opencode.ai/config.json"})
        );
        let tui: Value = serde_json::from_slice(&fs::read(tui(&env)).unwrap()).unwrap();
        assert_eq!(tui, json!({"$schema": "https://opencode.ai/tui.json"}));
        assert!(!sidecar(&env).exists());
        // Nothing is left to take out.
        assert!(preview().operations.is_empty());
    }

    #[test]
    fn target_off_puts_the_users_earlier_values_back_and_keeps_their_other_keys() {
        let env = Env::new("off-users-apply");
        let users = users_config();
        env.write_config(&users);
        env.apply();
        set_target(false);
        env.apply();
        let after = env.read_config();
        for path in ["share", "permission", "mcp.playwright"] {
            assert_eq!(
                serde_json::to_string(at(&after, path).unwrap()).unwrap(),
                serde_json::to_string(at(&users, path).unwrap()).unwrap(),
                "{path}"
            );
        }
        for path in ["provider", "mcp.theirs", "agent"] {
            assert_eq!(at(&after, path), at(&users, path), "{path}");
        }
        let mut expected = users.clone();
        expected["$schema"] = json!("https://opencode.ai/config.json");
        assert_eq!(
            serde_json::to_string(&after).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
    }

    #[test]
    fn an_edit_between_preview_and_apply_is_refused_and_the_file_stays_as_left() {
        for key in ["share", "plugin"] {
            let env = Env::new("off-edit");
            env.apply();
            set_target(false);
            let plan = preview();
            let mut config = env.read_config();
            config[key] = json!("DUMMY-EDIT-0f6");
            env.write_config(&config);
            let bytes = fs::read(env.config()).unwrap();
            let error = apply_setup(
                vec![SURFACE.to_string()],
                false,
                plan.plan_fingerprint,
                plan.preview_token,
            )
            .expect_err("refused");
            assert!(
                error.contains("Plan fingerprint mismatch: state changed after preview"),
                "{key}: {error}"
            );
            assert!(!error.contains("DUMMY"));
            assert_eq!(fs::read(env.config()).unwrap(), bytes, "{key}");
        }
    }

    #[test]
    fn a_removal_whose_validation_fails_gets_the_earlier_bytes_back() {
        let env = Env::new("off-validation");
        env.write_config(&users_config());
        env.apply();
        let config = fs::read(env.config()).unwrap();
        let tui_bytes = fs::read(tui(&env)).unwrap();
        let state = env.state_text();
        set_target(false);
        let plan = preview();
        crate::commands::setup::fail_validation_of(Some(ArtifactId::OpenCodeConfig));
        let result = apply_plan(plan);
        crate::commands::setup::fail_validation_of(None);
        assert!(!result.success, "{}", result.message);
        assert!(result.message.contains("validation"), "{}", result.message);
        assert_eq!(fs::read(env.config()).unwrap(), config);
        assert_eq!(fs::read(tui(&env)).unwrap(), tui_bytes);
        // Failed and restored, the other file never started: the record is kept as it was.
        assert_eq!(env.state_text(), state);
        let text = format!("{} {:?}", result.message, result.failed);
        for dummy in DUMMIES {
            assert!(!text.contains(dummy), "{dummy}");
        }
    }

    /// A user's `opencode.json` in the writer's form, with the raw bytes of a model the writer
    /// keeps.
    pub(super) const USERS_WRITER_FORM: &str = r#"{
  "model": "mine\/large",
  "share": "manual",
  "provider": {
    "mine": {
      "options": {
        "apiKey": "DUMMY-KEY-8d4"
      }
    }
  },
  "mcp": {
    "theirs": {
      "type": "remote"
    },
    "playwright": {
      "type": "local",
      "environment": {
        "TOKEN": "DUMMY-TOKEN-6b2"
      }
    }
  },
  "permission": {
    "bash": "ask"
  }
}
"#;

    #[test]
    fn a_write_then_a_removal_gives_back_a_writer_form_file_byte_for_byte() {
        let env = Env::new("off-bytes");
        fs::create_dir_all(env.config().parent().unwrap()).unwrap();
        fs::write(env.config(), USERS_WRITER_FORM).unwrap();
        env.apply();
        assert_ne!(fs::read_to_string(env.config()).unwrap(), USERS_WRITER_FORM);
        set_target(false);
        env.apply();
        let expected = USERS_WRITER_FORM.strip_suffix("\n}\n").unwrap().to_owned()
            + ",\n  \"$schema\": \"https://opencode.ai/config.json\"\n}\n";
        assert_eq!(fs::read_to_string(env.config()).unwrap(), expected);
    }

    #[test]
    fn after_a_removal_the_record_owns_neither_removed_nor_restored_paths() {
        let env = Env::new("off-record");
        env.write_config(&users_config());
        let first = env.apply();
        set_target(false);
        let removal = env.apply();
        let record = env.record();
        let owned = record.owned_values.clone().expect("per-path fields stay");
        assert!(owned.is_empty(), "{owned:?}");
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
        assert!(record.origin_unknown.is_empty());
        let tui_record = env.record_of(&ArtifactId::OpenCodeTui).expect("tui record");
        assert_eq!(tui_record.owned_values, Some(Default::default()));
        // The hash is what the removal left: the planner's gate holds for the next write.
        assert_eq!(
            Some(record.hash.clone()),
            crate::setup_fingerprint::artifact_installed_managed_digest(
                &ArtifactId::OpenCodeConfig,
                &env.ws,
                &env.home
            )
            .ok()
        );
        assert_ne!(first.transaction_id, removal.transaction_id);
        env.assert_invariant();
    }

    #[test]
    fn a_value_left_unproven_stays_owned_with_its_entry_and_alone_does_not_retire() {
        let env = Env::new("off-record-unproven");
        let id = write_over_users_share(&env);
        fs::write(env.backup(&id), r#"{"share": "auto"}"#).unwrap();
        let entry = env.record().replaced["share"].clone();
        set_target(false);
        env.apply();
        let record = env.record();
        assert_eq!(
            record.owned_values.unwrap().keys().collect::<Vec<_>>(),
            ["share"]
        );
        assert_eq!(record.replaced["share"], entry);
        assert_eq!(env.read_config()["share"], "disabled");
        assert!(preview().operations.is_empty());
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
    }

    #[test]
    fn a_removal_carries_the_role_models_of_the_record_forward() {
        let env = Env::new("off-role-models");
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        env.apply();
        let role_models = env.record().role_models;
        assert!(!role_models.is_empty());
        set_target(false);
        env.apply();
        assert_eq!(env.record().role_models, role_models);
        // The role models the app pinned went with the removal, and so did the main models.
        let after = env.read_config();
        assert!(after.get("agent").is_none(), "{after}");
        assert!(after.get("model").is_none(), "{after}");
        assert!(after.get("small_model").is_none(), "{after}");
    }

    #[test]
    fn after_a_removal_under_a_record_without_per_path_fields_it_has_none_still() {
        let env = Env::new("off-record-older");
        env.apply();
        env.make_records_older();
        set_target(false);
        env.apply();
        let record = env.record();
        assert_eq!(record.owned_values, None);
        assert!(record.replaced.is_empty() && record.origin_unknown.is_empty());
        assert!(env.read_config()["mcp"].get("playwright").is_none());
        assert_eq!(
            Some(record.hash),
            crate::setup_fingerprint::artifact_installed_managed_digest(
                &ArtifactId::OpenCodeConfig,
                &env.ws,
                &env.home
            )
            .ok()
        );
    }

    #[test]
    fn the_target_on_again_writes_over_the_restored_values_and_points_to_them_again() {
        let env = Env::new("off-on-again");
        env.write_config(&users_config());
        env.apply();
        set_target(false);
        env.apply();
        set_target(true);
        let again = env.apply();
        let record = env.record();
        let replaced: Vec<&String> = record.replaced.keys().collect();
        assert_eq!(replaced, ["mcp.playwright", "permission", "share"]);
        let users = users_config();
        for (path, entry) in &record.replaced {
            assert_eq!(entry.transaction, again.transaction_id);
            assert_eq!(
                entry.digest,
                super::replaced_values::digest(at(&users, path).unwrap()),
                "{path}"
            );
        }
        assert_eq!(env.read_config()["share"], "disabled");
        env.assert_invariant();
    }

    pub(super) fn undo(result: &SetupResult) -> SetupResult {
        crate::commands::setup::rollback_setup_transaction(result.transaction_id.clone(), false)
            .expect("undo")
    }

    fn records(env: &Env) -> Vec<crate::managed_state::ManagedArtifactRecord> {
        [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui]
            .iter()
            .map(|artifact| env.record_of(artifact).expect("record"))
            .collect()
    }

    /// The per-path part of the records, which an undo gives back.
    pub(super) fn per_path(env: &Env) -> Vec<String> {
        records(env)
            .into_iter()
            .map(|record| {
                serde_json::to_string(&(
                    record.owned_values,
                    record.replaced,
                    record.origin_unknown,
                ))
                .unwrap()
            })
            .collect()
    }

    #[test]
    fn the_undo_of_a_removal_puts_the_apps_values_back_and_owns_them_again() {
        let env = Env::new("off-undo");
        env.apply();
        let files = (
            fs::read(env.config()).unwrap(),
            fs::read(tui(&env)).unwrap(),
        );
        let known = per_path(&env);
        set_target(false);
        let removal = env.apply();
        let rolled = undo(&removal);
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(
            (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap()
            ),
            files
        );
        assert_eq!(per_path(&env), known);
        env.assert_invariant();
    }

    #[test]
    fn the_undo_of_a_restore_owns_the_apps_value_again_with_its_earlier_value() {
        let env = Env::new("off-undo-restore");
        env.write_config(&users_config());
        env.apply();
        let file = fs::read(env.config()).unwrap();
        let known = per_path(&env);
        assert!(!env.record().replaced.is_empty());
        set_target(false);
        let removal = env.apply();
        assert!(env.record().replaced.is_empty());
        let rolled = undo(&removal);
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(fs::read(env.config()).unwrap(), file);
        assert_eq!(per_path(&env), known);
        env.assert_invariant();
    }

    #[test]
    fn the_undo_of_a_removal_after_another_key_was_edited_merges_the_values_back() {
        let env = Env::new("off-undo-merge");
        env.write_config(&users_config());
        env.apply();
        let installed = env.read_config();
        let known = per_path(&env);
        set_target(false);
        let removal = env.apply();
        let mut edited = env.read_config();
        edited["plugin"] = json!(["mine"]);
        env.write_config(&edited);
        let rolled = undo(&removal);
        assert!(rolled.success, "{}", rolled.message);
        let after = env.read_config();
        assert_eq!(after["plugin"], json!(["mine"]));
        for path in super::removal::TEMPLATE_PATHS {
            assert_eq!(at(&after, path), at(&installed, path), "{path}");
        }
        assert_eq!(per_path(&env), known);
        env.assert_invariant();
    }

    #[test]
    fn the_undo_of_a_removal_after_a_managed_key_was_edited_is_refused() {
        let env = Env::new("off-undo-refused");
        env.write_config(&users_config());
        env.apply();
        set_target(false);
        let removal = env.apply();
        let mut edited = env.read_config();
        edited["snapshot"] = json!("DUMMY-SNAPSHOT-1a7");
        env.write_config(&edited);
        let bytes = fs::read(env.config()).unwrap();
        let state = env.state_text();
        let rolled = undo(&removal);
        assert!(!rolled.success);
        assert!(
            rolled.message.contains("Rollback preflight failed"),
            "{}",
            rolled.message
        );
        assert!(!format!("{} {:?}", rolled.message, rolled.failed).contains("DUMMY"));
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
        assert_eq!(env.state_text(), state);
    }

    #[test]
    fn a_rollback_of_a_removal_that_keeps_the_file_strips_the_record() {
        use super::replaced_values::{assert_knows_nothing_per_path, crash_and_recover, Crash};
        for crash in [
            Crash::AfterStateWrite,
            Crash::BeforeStateWrite,
            Crash::FileWriteInFlight,
        ] {
            let env = Env::new("off-crash");
            env.write_config(&users_config());
            env.apply();
            let snapshot = env.record();
            set_target(false);
            let removal = env.apply();
            let mut edited = env.read_config();
            edited["snapshot"] = json!(false);
            env.write_config(&edited);
            // The next apply recovers the transaction before anything else; with the target off
            // and nothing left to take out it would not start at all.
            set_target(true);
            crash_and_recover(&env, &removal, crash, &ArtifactId::OpenCodeConfig);
            assert_eq!(
                env.read_config()["snapshot"],
                json!(false),
                "the file is kept"
            );
            assert_knows_nothing_per_path(&env.record(), &snapshot);
        }
    }

    fn status_detail(env: &Env) -> String {
        crate::installation_status::status_for_surfaces(
            &[SetupSurfaceId::OpenCodeConfig],
            &env.ws,
            &env.home,
        )
        .expect("status")
        .surfaces[0]
            .detail
            .clone()
    }

    fn lookups() -> usize {
        crate::managed_state::opencode_removal::BACKUP_LOOKUPS.with(|count| count.get())
    }

    fn listing(root: &std::path::Path) -> Vec<PathBuf> {
        fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
                out.push(entry.path());
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    walk(&entry.path(), out);
                }
            }
        }
        let mut out = Vec::new();
        walk(root, &mut out);
        out.sort();
        out
    }

    #[test]
    fn the_status_says_the_values_go_at_the_next_update_and_counts_what_is_put_back() {
        let env = Env::new("off-status");
        env.write_config(&users_config());
        env.apply();
        set_target(false);
        let detail = status_detail(&env);
        assert_eq!(
            detail,
            "off · Riggverk's values are taken out of opencode.json and tui.json at the next update · 3 of your earlier values are put back"
        );
        for dummy in DUMMIES {
            assert!(!detail.contains(dummy));
        }
        env.apply();
        assert_ne!(status_detail(&env), detail);
    }

    #[test]
    fn a_status_refresh_reads_one_backup_per_transaction_and_creates_nothing() {
        let mut env = Env::new("off-status-reads");
        write_over_users_share(&env);
        // A template change writes again; the record points to that transaction's backup too (an
        // entry it cannot prove: the backup holds the app's value there).
        env.ship_template(|template| {
            template.insert("snapshot".into(), json!(false));
        });
        let second = env.apply();
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        let identity = crate::managed_state::artifact_identity(&ArtifactId::OpenCodeConfig);
        let record = state
            .artifacts
            .iter_mut()
            .find(|record| record.identity == identity)
            .unwrap();
        record.replaced.insert(
            "snapshot".into(),
            crate::managed_state::ReplacedValue {
                digest: super::replaced_values::digest(&json!("mine")),
                transaction: second.transaction_id.clone(),
            },
        );
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        let record = env.record();
        let transactions: std::collections::BTreeSet<&String> = record
            .replaced
            .values()
            .map(|entry| &entry.transaction)
            .collect();
        assert_eq!(transactions.len(), 2, "{:?}", record.replaced);
        set_target(false);
        let before = listing(&env.base);
        let start = lookups();
        planned(&env);
        assert_eq!(
            lookups() - start,
            2,
            "one lookup per transaction for a plan"
        );
        let start = lookups();
        status_detail(&env);
        let per_status = lookups() - start;
        assert_eq!(per_status, 2, "a status plans the surface once");
        // The command also decides whether the surface retires, which plans both files again.
        let start = lookups();
        crate::commands::setup::get_installation_status(vec![SURFACE.to_string()]).expect("status");
        assert_eq!(lookups() - start, 4);
        assert_eq!(listing(&env.base), before, "nothing created");
    }

    #[test]
    fn a_status_refresh_with_nothing_removable_reads_neither_the_file_nor_a_backup() {
        let env = Env::new("off-status-nothing");
        write_over_users_share(&env);
        // The app's values all changed: the record lists them, but nothing reaches a backup.
        let mut config = env.read_config();
        for path in TEMPLATE_PATHS {
            set_at(&mut config, path, json!("mine"));
        }
        env.write_config(&config);
        fs::remove_file(tui(&env)).unwrap();
        set_target(false);
        let start = lookups();
        let detail = status_detail(&env);
        assert_eq!(lookups(), start, "{detail}");
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
        // A record that lists nothing never opens the file: one that would be a conflict is not.
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        for record in &mut state.artifacts {
            if record.identity
                == crate::managed_state::artifact_identity(&ArtifactId::OpenCodeConfig)
            {
                record.owned_values = Some(Default::default());
                record.replaced.clear();
            }
        }
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        fs::write(env.config(), "{\n  // DUMMY-JSONC-4\n}\n").unwrap();
        let start = lookups();
        let detail = status_detail(&env);
        assert_eq!(lookups(), start);
        assert!(!detail.contains("comments"), "{detail}");
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::NoChange
        );
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
        assert!(!crate::setup_transaction::opencode_noted(
            &env.ws, &env.home
        ));
    }

    #[test]
    fn no_value_of_the_file_or_a_backup_reaches_a_plan_a_status_a_manifest_the_state_or_an_error() {
        let env = Env::new("off-secrecy");
        let users = users_config();
        env.write_config(&users);
        env.apply();
        set_target(false);
        let mut shown: Vec<String> = Vec::new();
        let status = || {
            serde_json::to_string(
                &crate::installation_status::status_for_surfaces(
                    &[SetupSurfaceId::OpenCodeConfig],
                    &env.ws,
                    &env.home,
                )
                .expect("status"),
            )
            .unwrap()
        };
        let plan = preview();
        shown.push(serde_json::to_string(&plan).unwrap());
        shown.extend(review(&plan));
        shown.push(status());

        // Refused: an edit since the preview, and a write that fails its validation.
        let mut edited = env.read_config();
        edited["share"] = json!("DUMMY-EDIT-2b8");
        env.write_config(&edited);
        shown.push(
            apply_setup(
                vec![SURFACE.to_string()],
                false,
                plan.plan_fingerprint,
                plan.preview_token,
            )
            .expect_err("refused"),
        );
        env.write_config(&env.read_config_with(|config| config["share"] = json!("disabled")));
        crate::commands::setup::fail_validation_of(Some(ArtifactId::OpenCodeConfig));
        let failed = apply_plan(preview());
        crate::commands::setup::fail_validation_of(None);
        assert!(!failed.success);
        shown.push(format!(
            "{} {:?} {:?}",
            failed.message, failed.failed, failed.manual_steps
        ));
        shown.push(
            fs::read_to_string(super::replaced_values::manifest_path_of(
                &failed.transaction_id,
            ))
            .unwrap(),
        );

        let removal = env.apply();
        shown.push(format!(
            "{} {:?} {:?}",
            removal.message, removal.applied, removal.manual_steps
        ));
        shown.push(
            fs::read_to_string(super::replaced_values::manifest_path_of(
                &removal.transaction_id,
            ))
            .unwrap(),
        );
        shown.push(env.state_text());
        shown.push(status());
        // The user's values are back, so they are in the file again: the point is where else.
        assert_eq!(
            env.read_config()["mcp"]["playwright"],
            users["mcp"]["playwright"]
        );

        let rolled = crate::commands::setup::rollback_setup_transaction(
            removal.transaction_id.clone(),
            false,
        )
        .expect("undo");
        assert!(rolled.success, "{}", rolled.message);
        shown.push(format!(
            "{} {:?} {:?}",
            rolled.message, rolled.rolled_back, rolled.failed
        ));
        shown.push(
            fs::read_to_string(super::replaced_values::manifest_path_of(
                &removal.transaction_id,
            ))
            .unwrap(),
        );
        shown.push(env.state_text());
        shown.push(status());
        for text in &shown {
            for dummy in DUMMIES.iter().chain(["DUMMY-EDIT-2b8"].iter()) {
                assert!(!text.contains(dummy), "{dummy} in {text}");
            }
        }
    }

    #[test]
    fn a_value_the_app_did_not_write_survives_the_removal_and_its_undo() {
        let env = Env::new("off-users-keys");
        let users = users_config();
        env.write_config(&users);
        env.apply();
        set_target(false);
        let removal = env.apply();
        let rolled = undo(&removal);
        assert!(rolled.success, "{}", rolled.message);
        let after = env.read_config();
        for path in ["provider", "mcp.theirs", "agent.mine"] {
            let value = |config: &Value| {
                let parts: Vec<&str> = path.split('.').collect();
                parts
                    .iter()
                    .try_fold(config, |value, part| value.get(*part))
                    .cloned()
            };
            assert_eq!(value(&after), value(&users), "{path}");
        }
    }

    #[test]
    fn an_earlier_value_that_cannot_be_proven_is_left_owned_whatever_the_reason() {
        for case in ["folder gone", "path missing"] {
            let env = Env::new("off-record-unproven-2");
            let id = write_over_users_share(&env);
            let entry = env.record().replaced["share"].clone();
            let backup = env.backup(&id);
            match case {
                "folder gone" => {
                    fs::remove_dir_all(backup.parent().unwrap().parent().unwrap()).unwrap()
                }
                _ => fs::write(&backup, r#"{"snapshot": true}"#).unwrap(),
            }
            set_target(false);
            env.apply();
            let record = env.record();
            assert!(
                record.owned_values.as_ref().unwrap().contains_key("share"),
                "{case}"
            );
            assert_eq!(record.replaced["share"], entry, "{case}");
            assert_eq!(env.read_config()["share"], "disabled", "{case}");
            assert!(preview().operations.is_empty(), "{case}");
        }
    }

    #[test]
    fn a_removal_applies_beside_a_file_of_the_surface_that_has_no_record() {
        for case in ["sidecar", "user's tui.json", "no tui.json"] {
            let env = Env::new("off-beside-unrecorded");
            env.write_config(&users_config());
            env.apply();
            let (artifact, path) = match case {
                "sidecar" => (ArtifactId::OpenCodePlaywrightMcp, sidecar(&env)),
                _ => (ArtifactId::OpenCodeTui, tui(&env)),
            };
            let identity = crate::managed_state::artifact_identity(&artifact);
            let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
            state.artifacts.retain(|record| record.identity != identity);
            crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
            match case {
                "sidecar" => {
                    fs::create_dir_all(path.parent().unwrap()).unwrap();
                    fs::write(&path, "{\n  \"mine\": true\n}\n").unwrap();
                }
                "user's tui.json" => fs::write(&path, "{\n  \"theme\": \"mine\"\n}\n").unwrap(),
                _ => fs::remove_file(&path).unwrap(),
            }
            let bytes = fs::read(&path).ok();
            set_target(false);
            env.apply();
            assert_eq!(fs::read(&path).ok(), bytes, "{case}");
            assert!(env.record_of(&artifact).is_none(), "{case}");
            assert_eq!(
                env.read_config()["share"],
                "manual",
                "{case}: the removal landed"
            );
        }
    }

    #[test]
    fn with_unreadable_settings_the_planner_falls_back_to_the_regular_plan() {
        let env = Env::new("off-settings-unreadable");
        env.apply();
        set_target(false);
        env.apply();
        let settings = crate::platform_paths::settings_file_path(
            &crate::platform_paths::PlatformEnv::from_process_env(),
            crate::platform_paths::Platform::current(),
        )
        .unwrap();
        fs::write(&settings, "not json").unwrap();
        assert!(!crate::setup_transaction::opencode_retiring(
            &env.ws, &env.home
        ));
        let kinds: Vec<(ArtifactId, OperationKind)> = planned(&env)
            .into_iter()
            .map(|p| (p.artifact, p.kind))
            .collect();
        // What the code does today, as for the MCP files: the settings decide nothing, so the
        // surface is planned as if its target were on (the regular write).
        assert!(
            kinds
                .iter()
                .any(|(artifact, kind)| *artifact == ArtifactId::OpenCodeConfig
                    && *kind == OperationKind::Update),
            "{kinds:?}"
        );
    }

    /// Makes the file at `path` one the app does not edit: a link, or a file with comments.
    pub(super) fn refuse(env: &Env, path: &std::path::Path, linked: bool) {
        if linked {
            let target = env.base.join(format!(
                "elsewhere-{}",
                path.file_name().unwrap().to_string_lossy()
            ));
            fs::copy(path, &target).unwrap();
            fs::remove_file(path).unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, path).unwrap();
        } else {
            let text = fs::read_to_string(path).unwrap();
            fs::write(path, format!("// DUMMY-JSONC-3\n{text}")).unwrap();
        }
    }

    #[test]
    fn a_file_the_app_cannot_edit_while_the_target_is_off_is_left_with_a_note() {
        for (file, linked) in [
            ("opencode.json", false),
            ("opencode.json", true),
            ("tui.json", false),
            ("tui.json", true),
        ] {
            if linked && !cfg!(unix) {
                continue;
            }
            let env = Env::new("off-refused");
            env.apply();
            let (artifact, path, other) = if file == "tui.json" {
                (ArtifactId::OpenCodeTui, tui(&env), env.config())
            } else {
                (ArtifactId::OpenCodeConfig, env.config(), tui(&env))
            };
            refuse(&env, &path, linked);
            let bytes = fs::read(&path).unwrap();
            fs::remove_file(&other).unwrap();
            set_target(false);
            assert_eq!(
                kind_of(&env, &artifact),
                OperationKind::NoChange,
                "{file} {linked}"
            );
            assert!(
                !crate::setup_transaction::opencode_retiring(&env.ws, &env.home),
                "{file} {linked}"
            );
            let plan = preview();
            assert!(
                plan.operations.is_empty(),
                "{file} {linked}: {:?}",
                plan.operations
            );
            assert!(plan.conflicts.is_empty(), "{file} {linked}");
            let reason = if linked {
                "the file is a link or not a regular file"
            } else {
                "the file has comments"
            };
            let note = format!("off · Riggverk's values stay in {file}: {reason}");
            assert_eq!(status_detail(&env), note, "{file} {linked}");
            // The status a harness page asks for names the surface for its note.
            let status = crate::commands::setup::get_installation_status(vec![SURFACE.to_string()])
                .expect("status");
            let details: Vec<&String> = status
                .surfaces
                .iter()
                .filter(|surface| surface.surface == SetupSurfaceId::OpenCodeConfig)
                .map(|surface| &surface.detail)
                .collect();
            assert_eq!(details, [&note], "{file} {linked}");
            assert_eq!(fs::read(&path).unwrap(), bytes, "{file} {linked}");
        }
    }

    #[test]
    fn a_file_the_app_cannot_edit_beside_a_removal_is_left_while_the_other_goes() {
        for file in ["opencode.json", "tui.json"] {
            let env = Env::new("off-refused-beside");
            env.apply();
            let (artifact, path, other) = if file == "tui.json" {
                (ArtifactId::OpenCodeTui, tui(&env), "opencode.json")
            } else {
                (ArtifactId::OpenCodeConfig, env.config(), "tui.json")
            };
            refuse(&env, &path, false);
            let bytes = fs::read(&path).unwrap();
            let record = env.record_text(&artifact);
            set_target(false);
            assert_eq!(kind_of(&env, &artifact), OperationKind::NoChange, "{file}");
            let first = preview();
            let second = preview();
            assert!(first.plan_fingerprint.is_some(), "{file}");
            assert_eq!(first.plan_fingerprint, second.plan_fingerprint, "{file}");
            let lines = review(&first);
            assert!(!lines.is_empty(), "{file}");
            assert!(
                lines
                    .iter()
                    .all(|line| line.starts_with(&format!("~ {other} "))),
                "{file}: {lines:?}"
            );
            assert!(first.conflicts.is_empty(), "{file}");
            assert!(
                status_detail(&env).ends_with(&format!(
                    " · Riggverk's values stay in {file}: the file has comments"
                )),
                "{file}: {}",
                status_detail(&env)
            );
            env.apply();
            assert_eq!(fs::read(&path).unwrap(), bytes, "{file}");
            assert_eq!(env.record_text(&artifact), record, "{file}");
            let other_path = if file == "tui.json" {
                env.config()
            } else {
                tui(&env)
            };
            let after = fs::read_to_string(other_path).unwrap();
            let after: Value = serde_json::from_str(&after).unwrap();
            assert_eq!(after.as_object().unwrap().len(), 1, "{file}");
            assert!(after["$schema"].is_string(), "{file}");
            // Strict JSON again: the next preview takes the values out.
            let strict = String::from_utf8(bytes)
                .unwrap()
                .replacen("// DUMMY-JSONC-3\n", "", 1);
            fs::write(&path, strict).unwrap();
            let lines = review(&preview());
            assert!(
                lines
                    .iter()
                    .any(|line| line.starts_with(&format!("~ {file} "))),
                "{file}: {lines:?}"
            );
        }
    }

    #[test]
    fn the_hash_alone_proves_the_entry_when_the_file_holds_a_model_of_the_users() {
        // The record's hash leaves out a `model` the render lacks; `opencode_record_holds` hashes
        // the projection with it, so only the hash proof sees that the file is as the app left it.
        let env = Env::new("off-older-hash-model");
        env.write_config(&json!({"model": "mine/large"}));
        env.apply();
        env.make_records_older();
        assert!(!crate::setup_fingerprint::opencode_record_holds(
            &env.ws,
            &env.home,
            &env.record().hash
        ));
        unsafe { std::env::set_var("PLAYWRIGHT_MCP_VERSION", "0.0.1-other") };
        set_target(false);
        assert_eq!(
            review(&preview()),
            [removed_line("opencode.json", "mcp.playwright")]
        );
    }

    #[test]
    fn the_status_text_counts_each_case_exactly() {
        // Nothing put back.
        let env = Env::new("off-status-none");
        env.apply();
        set_target(false);
        assert_eq!(
            status_detail(&env),
            "off · Riggverk's values are taken out of opencode.json and tui.json at the next update"
        );
        drop(env);
        // One earlier value put back.
        let env = Env::new("off-status-one");
        write_over_users_share(&env);
        set_target(false);
        assert_eq!(
            status_detail(&env),
            "off · Riggverk's values are taken out of opencode.json and tui.json at the next update · 1 of your earlier values is put back"
        );
        drop(env);
        // Only tui.json: every value of the app's in opencode.json changed.
        let env = Env::new("off-status-tui");
        env.apply();
        let mut config = env.read_config();
        for path in TEMPLATE_PATHS {
            set_at(&mut config, path, json!("mine"));
        }
        env.write_config(&config);
        set_target(false);
        assert_eq!(
            status_detail(&env),
            "off · Riggverk's values are taken out of tui.json at the next update"
        );
    }

    #[test]
    fn a_status_without_a_backup_root_counts_the_value_as_not_put_back_and_creates_nothing() {
        let env = Env::new("off-status-no-root");
        write_over_users_share(&env);
        set_target(false);
        let missing = env.base.join("gone").join("backups");
        unsafe { std::env::set_var("RIGGVERK_BACKUP_DIR", &missing) };
        let before = listing(&env.base);
        let start = lookups();
        assert_eq!(
            status_detail(&env),
            "off · Riggverk's values are taken out of opencode.json and tui.json at the next update"
        );
        assert_eq!(lookups() - start, 1, "the entry reaches the restore row");
        assert_eq!(listing(&env.base), before);
        assert!(!missing.exists() && !missing.parent().unwrap().exists());
    }

    #[test]
    fn no_backup_is_looked_up_for_a_path_of_unknown_origin() {
        let env = Env::new("off-no-lookup");
        let id = write_over_users_share(&env);
        let mut config = env.read_config();
        config["model"] = json!("app/large");
        env.write_config(&config);
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        let identity = crate::managed_state::artifact_identity(&ArtifactId::OpenCodeConfig);
        let record = state
            .artifacts
            .iter_mut()
            .find(|record| record.identity == identity)
            .unwrap();
        let owned = record.owned_values.as_mut().unwrap();
        owned.insert(
            "model".into(),
            super::replaced_values::digest(&json!("app/large")),
        );
        record.replaced.insert(
            "model".into(),
            crate::managed_state::ReplacedValue {
                digest: super::replaced_values::digest(&json!("mine/large")),
                transaction: id.clone(),
            },
        );
        // By hand: paths both of unknown origin and with an earlier value.
        record.origin_unknown.insert("share".into());
        record.origin_unknown.insert("model".into());
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        set_target(false);
        let start = lookups();
        planned(&env);
        assert_eq!(lookups() - start, 0);
        // A model with an earlier value is looked up like every other value.
        let record = state
            .artifacts
            .iter_mut()
            .find(|record| record.identity == identity)
            .unwrap();
        record.origin_unknown.remove("model");
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        let start = lookups();
        planned(&env);
        assert_eq!(lookups() - start, 1);
    }

    #[test]
    fn a_reordered_permission_block_stays_in_the_users_order_after_the_removal() {
        let env = Env::new("off-reordered-apply");
        env.apply();
        let mut config = env.read_config();
        let reordered: serde_json::Map<String, Value> = config["permission"]
            .as_object()
            .unwrap()
            .iter()
            .rev()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        config["permission"] = Value::Object(reordered.clone());
        env.write_config(&config);
        set_target(false);
        env.apply();
        let after = env.read_config();
        assert_eq!(
            serde_json::to_string(&after["permission"]).unwrap(),
            serde_json::to_string(&Value::Object(reordered)).unwrap()
        );
        assert!(after.get("share").is_none());
    }

    #[test]
    fn a_tui_json_removal_whose_validation_fails_gets_both_files_back() {
        let env = Env::new("off-validation-tui");
        env.write_config(&users_config());
        env.apply();
        let config = fs::read(env.config()).unwrap();
        let tui_bytes = fs::read(tui(&env)).unwrap();
        let state = env.state_text();
        set_target(false);
        let plan = preview();
        crate::commands::setup::fail_validation_of(Some(ArtifactId::OpenCodeTui));
        let result = apply_plan(plan);
        crate::commands::setup::fail_validation_of(None);
        assert!(!result.success, "{}", result.message);
        assert_eq!(fs::read(env.config()).unwrap(), config);
        assert_eq!(fs::read(tui(&env)).unwrap(), tui_bytes);
        assert_eq!(env.state_text(), state);
    }

    #[test]
    fn the_undo_of_a_restore_the_user_edited_since_is_refused() {
        let env = Env::new("off-undo-edited-restore");
        write_over_users_share(&env);
        set_target(false);
        let removal = env.apply();
        assert_eq!(env.read_config()["share"], "manual");
        let mut edited = env.read_config();
        edited["share"] = json!("DUMMY-SHARE-3c9");
        env.write_config(&edited);
        let bytes = fs::read(env.config()).unwrap();
        let state = env.state_text();
        let rolled = undo(&removal);
        assert!(!rolled.success);
        assert!(
            rolled.message.contains("Rollback preflight failed"),
            "{}",
            rolled.message
        );
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
        assert_eq!(env.state_text(), state);
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_file_beside_a_removal_is_left_unfollowed_while_the_other_goes() {
        for file in ["opencode.json", "tui.json"] {
            let env = Env::new("off-linked-beside");
            env.apply();
            let (artifact, path, other, other_path) = if file == "tui.json" {
                (
                    ArtifactId::OpenCodeTui,
                    tui(&env),
                    "opencode.json",
                    env.config(),
                )
            } else {
                (
                    ArtifactId::OpenCodeConfig,
                    env.config(),
                    "tui.json",
                    tui(&env),
                )
            };
            refuse(&env, &path, true);
            let target = fs::read_link(&path).unwrap();
            let bytes = fs::read(&target).unwrap();
            let record = env.record_text(&artifact);
            set_target(false);
            assert_eq!(kind_of(&env, &artifact), OperationKind::NoChange, "{file}");
            let first = preview();
            let second = preview();
            assert!(first.plan_fingerprint.is_some(), "{file}");
            assert_eq!(first.plan_fingerprint, second.plan_fingerprint, "{file}");
            let lines = review(&first);
            assert!(!lines.is_empty(), "{file}");
            assert!(
                lines
                    .iter()
                    .all(|line| line.starts_with(&format!("~ {other} "))),
                "{file}: {lines:?}"
            );
            assert!(first.conflicts.is_empty(), "{file}");
            env.apply();
            assert!(
                fs::symlink_metadata(&path)
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{file}"
            );
            assert_eq!(
                fs::read(&target).unwrap(),
                bytes,
                "{file}: the link is not followed"
            );
            assert_eq!(env.record_text(&artifact), record, "{file}");
            let after: Value = serde_json::from_slice(&fs::read(other_path).unwrap()).unwrap();
            assert_eq!(after.as_object().unwrap().len(), 1, "{file}");
            assert!(after["$schema"].is_string(), "{file}");
            // A regular file again: the next preview takes the values out.
            fs::remove_file(&path).unwrap();
            fs::write(&path, &bytes).unwrap();
            let lines = review(&preview());
            assert!(
                lines
                    .iter()
                    .any(|line| line.starts_with(&format!("~ {file} "))),
                "{file}: {lines:?}"
            );
        }
    }

    #[test]
    fn no_value_of_a_file_the_app_cannot_edit_reaches_the_preview_or_the_status() {
        let env = Env::new("off-refused-leak");
        env.write_config(&users_config());
        env.apply();
        // The user's values are back in the file, which the user then gives a comment.
        let text = fs::read_to_string(env.config()).unwrap();
        fs::write(env.config(), format!("// DUMMY-JSONC-3\n{text}")).unwrap();
        set_target(false);
        let plan = preview();
        let mut shown = vec![serde_json::to_string(&plan).unwrap()];
        shown.extend(review(&plan));
        shown.push(
            serde_json::to_string(
                &crate::installation_status::status_for_surfaces(
                    &[SetupSurfaceId::OpenCodeConfig],
                    &env.ws,
                    &env.home,
                )
                .unwrap(),
            )
            .unwrap(),
        );
        shown.push(
            serde_json::to_string(
                &crate::commands::setup::get_installation_status(vec![SURFACE.to_string()])
                    .unwrap(),
            )
            .unwrap(),
        );
        assert!(shown
            .iter()
            .any(|text| text.contains("stay in opencode.json")));
        for text in &shown {
            for dummy in DUMMIES.iter().chain(["DUMMY-JSONC-3"].iter()) {
                assert!(!text.contains(dummy), "{dummy} in {text}");
            }
        }
    }

    /// A fresh install over the user's `share`, `permission` and Playwright entry, then the target
    /// off and the removal applied; the user's edit while off (`edit`), then the target on.
    fn on_again_after(label: &str, edit: impl FnOnce(&mut Value)) -> Env {
        let env = Env::new(label);
        env.write_config(&users_config());
        env.apply();
        set_target(false);
        env.apply();
        let mut config = env.read_config();
        edit(&mut config);
        env.write_config(&config);
        set_target(true);
        env
    }

    #[test]
    fn after_a_removal_the_target_on_again_plans_an_update_whatever_the_user_changed() {
        type Edit = fn(&mut Value);
        let cases: [(&str, Edit); 4] = [
            ("restored value edited", |config| {
                config["share"] = json!("mine-later")
            }),
            ("removed key added back", |config| {
                config["autoupdate"] = json!(false)
            }),
            ("unmanaged key only", |config| {
                config["plugin"] = json!(["mine"])
            }),
            ("no edit", |_| {}),
        ];
        for (case, edit) in cases {
            let env = on_again_after("on-again-cases", edit);
            assert!(env.record().after_removal, "{case}");
            assert_eq!(
                kind_of(&env, &ArtifactId::OpenCodeConfig),
                OperationKind::Update,
                "{case}"
            );
            let plan = preview();
            assert!(plan.conflicts.is_empty(), "{case}: {:?}", plan.conflicts);
        }
    }

    #[test]
    fn the_write_after_a_removal_points_to_the_values_it_goes_over_and_drops_the_mark() {
        let env = on_again_after("on-again-record", |config| {
            config["share"] = json!("mine-later");
            config["autoupdate"] = json!(false);
        });
        let lines = review(&preview());
        for line in [
            r#"~ opencode.json share (now "mine-later"; becomes "disabled")"#,
            r#"~ opencode.json autoupdate (now false; becomes "notify")"#,
        ] {
            assert!(lines.iter().any(|shown| shown == line), "{line}: {lines:?}");
        }
        let write = env.apply();
        let record = env.record();
        assert!(!record.after_removal);
        let users = users_config();
        for (path, value) in [
            ("share", json!("mine-later")),
            ("autoupdate", json!(false)),
            // Put back by the removal, gone over again by this write.
            ("permission", users["permission"].clone()),
            ("mcp.playwright", users["mcp"]["playwright"].clone()),
        ] {
            let entry = &record.replaced[path];
            assert_eq!(entry.transaction, write.transaction_id, "{path}");
            assert_eq!(
                entry.digest,
                super::replaced_values::digest(&value),
                "{path}"
            );
        }
        env.assert_invariant();

        // Off again: the user's values from before that write come back.
        set_target(false);
        env.apply();
        let after = env.read_config();
        assert_eq!(after["share"], "mine-later");
        assert_eq!(after["autoupdate"], false);
        assert_eq!(after["permission"], users["permission"]);
        assert_eq!(after["mcp"]["playwright"], users["mcp"]["playwright"]);
    }

    #[test]
    fn under_a_record_without_per_path_fields_an_entry_the_user_adds_while_off_is_theirs() {
        let users_entry = json!({"type": "local", "command": ["mine"]});
        for adds in [true, false] {
            let env = Env::new("on-again-older");
            env.apply();
            env.make_records_older();
            set_target(false);
            env.apply();
            assert!(env.read_config()["mcp"].get("playwright").is_none());
            assert!(env.record().after_removal, "{adds}");
            if adds {
                let mut config = env.read_config();
                config["mcp"]["playwright"] = users_entry.clone();
                env.write_config(&config);
            }
            set_target(true);
            assert_eq!(
                kind_of(&env, &ArtifactId::OpenCodeConfig),
                OperationKind::Update
            );
            let write = env.apply();
            let record = env.record();
            let owned = record.owned_values.clone().expect("per-path fields now");
            assert!(owned.contains_key("mcp.playwright"), "{adds}");
            if adds {
                let entry = &record.replaced["mcp.playwright"];
                assert_eq!(entry.transaction, write.transaction_id);
                assert_eq!(entry.digest, super::replaced_values::digest(&users_entry));
                set_target(false);
                env.apply();
                assert_eq!(env.read_config()["mcp"]["playwright"], users_entry);
            } else {
                assert!(!record.replaced.contains_key("mcp.playwright"));
            }
        }
    }

    #[test]
    fn the_undo_of_the_write_after_a_removal_gives_the_mark_back() {
        let env = on_again_after("on-again-undo", |config| {
            config["share"] = json!("mine-later")
        });
        let before = fs::read(env.config()).unwrap();
        let write = env.apply();
        let rolled = undo(&write);
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(fs::read(env.config()).unwrap(), before);
        assert!(env.record().after_removal);
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::Update
        );
    }

    #[test]
    fn only_a_removal_that_writes_sets_the_mark_and_without_it_the_record_gates_as_before() {
        let env = Env::new("on-again-no-mark");
        env.apply();
        // Every value of the app's changed: the target off takes nothing out.
        let mut config = env.read_config();
        for path in TEMPLATE_PATHS {
            set_at(&mut config, path, json!("mine"));
        }
        env.write_config(&config);
        fs::remove_file(tui(&env)).unwrap();
        set_target(false);
        assert!(preview().operations.is_empty());
        let _ = fs::remove_file(env.home.join(".config/opencode/AGENTS.md"));
        env.apply_surfaces(&["open_code_rules"]);
        assert!(!env.record().after_removal);
        set_target(true);
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::Conflict
        );
    }

    #[test]
    fn after_a_removal_a_file_with_comments_is_still_a_conflict_with_the_target_on() {
        let env = on_again_after("on-again-jsonc", |_| {});
        let text = fs::read_to_string(env.config()).unwrap();
        fs::write(env.config(), format!("// mine\n{text}")).unwrap();
        // `tui.json` as the app writes it: the surface is the conflict alone (beside an update of
        // the other file, the preview cannot fingerprint the file today; see the report).
        let template = crate::setup_roots::bundled_root()
            .unwrap()
            .join("templates/tui.json");
        fs::copy(template, tui(&env)).unwrap();
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::Conflict
        );
        let plan = preview();
        let text = serde_json::to_string(&plan).unwrap();
        assert!(text.contains("comments"), "{text}");
    }

    #[test]
    fn the_status_payload_carries_the_note_of_a_left_file_in_its_row() {
        let env = Env::new("off-note-payload");
        env.apply();
        refuse(&env, &env.config(), false);
        fs::remove_file(tui(&env)).unwrap();
        set_target(false);
        let status =
            crate::commands::setup::get_installation_status(vec![SURFACE.to_string()]).unwrap();
        let rows: Vec<serde_json::Value> = serde_json::to_value(&status).unwrap()["surfaces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| json!({"surface": row["surface"], "state": row["state"], "detail": row["detail"]}))
            .collect();
        assert_eq!(
            rows,
            [json!({
                "surface": "open_code_config",
                "state": "current",
                "detail": "off · Riggverk's values stay in opencode.json: the file has comments",
            })]
        );
    }

    /// An install whose records then lose their per-path fields, the target off and the removal
    /// of the Playwright entry applied (the mark set).
    fn older_record_after_a_removal(label: &str) -> Env {
        let env = Env::new(label);
        env.apply();
        env.make_records_older();
        set_target(false);
        env.apply();
        let record = env.record();
        assert!(record.after_removal && record.owned_values.is_none());
        env
    }

    #[test]
    fn under_a_record_without_per_path_fields_the_users_edit_while_off_comes_back() {
        let env = older_record_after_a_removal("on-again-older-edit");
        let mut config = env.read_config();
        config["share"] = json!("mine-later");
        env.write_config(&config);
        set_target(true);
        let write = env.apply();
        let record = env.record();
        let entry = &record.replaced["share"];
        assert_eq!(entry.transaction, write.transaction_id);
        assert_eq!(
            entry.digest,
            super::replaced_values::digest(&json!("mine-later"))
        );
        assert!(
            !record.origin_unknown.contains("share"),
            "{:?}",
            record.origin_unknown
        );
        env.assert_invariant();
        set_target(false);
        env.apply();
        assert_eq!(env.read_config()["share"], "mine-later");
    }

    #[test]
    fn under_a_record_without_per_path_fields_the_next_off_gives_back_the_file_before_the_on() {
        let mut env = older_record_after_a_removal("on-again-older-template");
        // A newer template changes `share`; `snapshot` stays as the older version wrote it.
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        let before_on = fs::read(env.config()).unwrap();
        set_target(true);
        let write = env.apply();
        let record = env.record();
        assert_eq!(record.replaced["share"].transaction, write.transaction_id);
        let owned = record.owned_values.clone().expect("per-path fields now");
        assert!(
            !owned.contains_key("snapshot"),
            "an equal value is not adopted"
        );
        assert!(
            record.origin_unknown.is_empty(),
            "{:?}",
            record.origin_unknown
        );
        set_target(false);
        env.apply();
        assert_eq!(fs::read(env.config()).unwrap(), before_on);
    }

    #[test]
    fn a_marked_record_stripped_by_a_rollback_records_the_next_write_like_a_first_install() {
        use super::replaced_values::{crash_and_recover, Crash};
        let env = Env::new("on-again-stripped");
        env.apply();
        set_target(false);
        env.apply();
        set_target(true);
        let on = env.apply();
        // The user changes a managed key; the on-again write is rolled back, the file kept.
        let mut edited = env.read_config();
        edited["share"] = json!("mine-later");
        env.write_config(&edited);
        crash_and_recover(
            &env,
            &on,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        let record = env.record();
        assert!(
            record.after_removal && record.owned_values.is_none(),
            "{record:?}"
        );
        let write = env.apply();
        let record = env.record();
        let entry = &record.replaced["share"];
        assert_eq!(entry.transaction, write.transaction_id);
        assert_eq!(
            entry.digest,
            super::replaced_values::digest(&json!("mine-later"))
        );
        assert!(
            record.origin_unknown.is_empty(),
            "{:?}",
            record.origin_unknown
        );
    }

    #[test]
    fn with_the_target_on_throughout_an_edit_of_a_managed_key_is_a_conflict() {
        let env = Env::new("on-throughout-conflict");
        env.apply();
        let mut config = env.read_config();
        config["share"] = json!("mine");
        env.write_config(&config);
        assert!(!env.record().after_removal);
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::Conflict
        );
    }

    #[test]
    fn tui_json_after_a_removal_is_written_like_a_first_install_and_its_value_comes_back() {
        let env = Env::new("on-again-tui");
        env.apply();
        set_target(false);
        env.apply();
        let record = env.record_of(&ArtifactId::OpenCodeTui).unwrap();
        assert!(record.after_removal);
        fs::write(tui(&env), "{\n  \"theme\": \"mine\"\n}\n").unwrap();
        set_target(true);
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeTui),
            OperationKind::Update
        );
        let write = env.apply();
        let record = env.record_of(&ArtifactId::OpenCodeTui).unwrap();
        assert!(!record.after_removal);
        let entry = &record.replaced["theme"];
        assert_eq!(entry.transaction, write.transaction_id);
        assert_eq!(entry.digest, super::replaced_values::digest(&json!("mine")));
        set_target(false);
        env.apply();
        assert_eq!(
            fs::read_to_string(tui(&env)).unwrap(),
            "{\n  \"theme\": \"mine\",\n  \"$schema\": \"https://opencode.ai/tui.json\"\n}\n"
        );
    }

    #[test]
    fn the_undo_of_a_removal_leaves_no_mark() {
        let env = Env::new("undo-removal-mark");
        env.apply();
        set_target(false);
        let removal = env.apply();
        assert!(env.record().after_removal);
        let rolled = undo(&removal);
        assert!(rolled.success, "{}", rolled.message);
        assert!(!env.record().after_removal);
        assert!(
            !env.record_of(&ArtifactId::OpenCodeTui)
                .unwrap()
                .after_removal
        );
    }

    #[test]
    fn a_file_put_back_by_hand_keeps_the_mark_until_the_next_write() {
        let env = Env::new("on-again-by-hand");
        env.apply();
        let written = (
            fs::read(env.config()).unwrap(),
            fs::read(tui(&env)).unwrap(),
        );
        set_target(false);
        env.apply();
        // The user puts the app's values back by hand; with the target on nothing is to write.
        fs::write(env.config(), &written.0).unwrap();
        fs::write(tui(&env), &written.1).unwrap();
        set_target(true);
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::NoChange
        );
        let _ = fs::remove_file(env.home.join(".config/opencode/AGENTS.md"));
        env.apply_surfaces(&["open_code_rules"]);
        assert!(
            env.record().after_removal,
            "an apply that writes nothing keeps the mark"
        );
        // A later edit of a managed key: still no conflict, and the write points to the edit.
        let mut config = env.read_config();
        config["share"] = json!("mine-later");
        env.write_config(&config);
        assert_eq!(
            kind_of(&env, &ArtifactId::OpenCodeConfig),
            OperationKind::Update
        );
        let write = env.apply();
        let record = env.record();
        assert!(!record.after_removal);
        let entry = &record.replaced["share"];
        assert_eq!(entry.transaction, write.transaction_id);
        assert_eq!(
            entry.digest,
            super::replaced_values::digest(&json!("mine-later"))
        );
    }
}

/// What a full uninstall does with `opencode.json` and `tui.json`: the removal a target that is
/// off plans, whatever the targets and the harness say. Real previews and applies against a temp
/// HOME; the values are dummies and none may leave the files.
mod uninstall {
    use std::fs;
    use std::path::Path;

    use serde_json::{json, Value};

    use super::removal::{
        per_path, planned, refuse, removed_line, restored_line, set_harness, set_target, sidecar,
        tui, undo, users_config, DUMMIES, TEMPLATE_PATHS, TUI_KEYS,
    };
    use super::replaced_values::{at, manifest_path_of, Env};
    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{
        apply_uninstall, preview_uninstall, SetupResult, UninstallPlanView,
    };
    use crate::setup_transaction::{plan_artifacts_for_uninstall, UninstallArtifactPlan};

    const FILES: [ArtifactId; 2] = [ArtifactId::OpenCodeConfig, ArtifactId::OpenCodeTui];

    fn uninstall() -> SetupResult {
        let view = preview_uninstall().expect("uninstall preview");
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "uninstall: {}", result.message);
        result
    }

    fn plan(env: &Env) -> UninstallArtifactPlan {
        plan_artifacts_for_uninstall(&env.ws, &env.home).expect("uninstall plan")
    }

    fn edits(env: &Env) -> Vec<ArtifactId> {
        plan(env).edits.into_iter().map(|op| op.artifact).collect()
    }

    /// The lines the preview gives the edited file at `path`; none when it is not edited.
    fn lines(view: &UninstallPlanView, path: &Path) -> Vec<String> {
        view.edited
            .iter()
            .filter(|item| Path::new(&item.path) == path)
            .flat_map(|item| item.details.clone())
            .collect()
    }

    fn listed(items: &[crate::commands::setup::UninstallItem], path: &Path) -> bool {
        items.iter().any(|item| Path::new(&item.path) == path)
    }

    fn only_schema(file: &str) -> Value {
        json!({"$schema": format!("https://opencode.ai/{file}.json")})
    }

    #[test]
    fn uninstall_after_a_fresh_install_takes_out_everything_the_app_added() {
        let env = Env::new("uninstall-fresh");
        env.apply();
        let before = (
            fs::read(env.config()).unwrap(),
            fs::read(tui(&env)).unwrap(),
        );
        // The target is on, as at most uninstalls.
        let view = preview_uninstall().expect("uninstall preview");
        let config_lines: Vec<String> = TEMPLATE_PATHS
            .iter()
            .map(|path| removed_line("opencode.json", path))
            .collect();
        let tui_lines: Vec<String> = TUI_KEYS
            .iter()
            .map(|key| removed_line("tui.json", key))
            .collect();
        assert_eq!(lines(&view, &env.config()), config_lines);
        assert_eq!(lines(&view, &tui(&env)), tui_lines);
        // A file the uninstall edits is listed as edited only.
        for path in [env.config(), tui(&env)] {
            assert!(!listed(&view.merged, &path), "{}", path.display());
            assert!(!listed(&view.removable, &path), "{}", path.display());
        }
        assert!(!listed(&view.merged, &sidecar(&env)));
        assert!(!listed(&view.removable, &sidecar(&env)));
        assert!(!listed(&view.edited, &sidecar(&env)));
        assert!(!listed(&view.preserved, &sidecar(&env)));
        assert!(!sidecar(&env).exists());
        assert!(
            view.summary.contains("taken out of 2 file(s)"),
            "{}",
            view.summary
        );
        // A preview writes nothing.
        assert_eq!(
            (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap(),
            ),
            before
        );

        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert_eq!(env.read_config(), only_schema("config"));
        let after: Value = serde_json::from_slice(&fs::read(tui(&env)).unwrap()).unwrap();
        assert_eq!(after, only_schema("tui"));
        assert!(!sidecar(&env).exists());
        // Nothing is left to take out: the files are left in place from now on.
        assert!(edits(&env).is_empty());
        let again = preview_uninstall().expect("second preview");
        assert!(listed(&again.merged, &env.config()));
        assert!(again.edited.is_empty() && again.plan_fingerprint.is_none());
    }

    #[test]
    fn uninstall_puts_the_users_earlier_values_back_and_keeps_their_other_keys() {
        let env = Env::new("uninstall-users");
        let users = users_config();
        env.write_config(&users);
        env.apply();
        let view = preview_uninstall().expect("uninstall preview");
        let shown = lines(&view, &env.config());
        for path in ["mcp.playwright", "permission", "share"] {
            assert!(shown.contains(&restored_line(path)), "{path}: {shown:?}");
        }
        assert!(
            shown.contains(&removed_line("opencode.json", "agent.plan.permission")),
            "{shown:?}"
        );
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        let mut expected = users.clone();
        expected["$schema"] = json!("https://opencode.ai/config.json");
        assert_eq!(
            serde_json::to_string(&env.read_config()).unwrap(),
            serde_json::to_string(&expected).unwrap()
        );
    }

    #[test]
    fn the_uninstall_plans_the_removal_a_target_that_is_off_plans() {
        let env = Env::new("uninstall-same-plan");
        env.write_config(&users_config());
        env.apply();
        let uninstall = plan(&env);
        set_target(false);
        let off = planned(&env);
        for artifact in FILES {
            let edit = uninstall
                .edits
                .iter()
                .find(|op| op.artifact == artifact)
                .expect("edit");
            let removal = off.iter().find(|op| op.artifact == artifact).expect("off");
            assert!(edit.rules_rewrite.is_some(), "{artifact:?}");
            assert_eq!(edit.rules_rewrite, removal.rules_rewrite, "{artifact:?}");
            assert_eq!(edit.settings, removal.settings, "{artifact:?}");
            assert_eq!(
                (edit.kind, edit.previous_state, edit.rollback_action),
                (
                    removal.kind,
                    removal.previous_state,
                    removal.rollback_action
                ),
                "{artifact:?}"
            );
        }
    }

    #[test]
    fn uninstall_acts_whatever_the_target_and_the_harness_say() {
        for (target, harness) in [(false, true), (true, false), (false, false)] {
            let env = Env::new("uninstall-off");
            env.apply();
            let files = (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap(),
            );
            set_target(target);
            set_harness(harness);
            let result = uninstall();
            assert_eq!(
                env.read_config(),
                only_schema("config"),
                "target {target}, harness {harness}"
            );
            let after: Value = serde_json::from_slice(&fs::read(tui(&env)).unwrap()).unwrap();
            assert_eq!(
                after,
                only_schema("tui"),
                "target {target}, harness {harness}"
            );
            // The undo does not ask the settings either.
            let rolled = undo(&result);
            assert!(rolled.success, "{}", rolled.message);
            assert_eq!(
                (
                    fs::read(env.config()).unwrap(),
                    fs::read(tui(&env)).unwrap()
                ),
                files,
                "target {target}, harness {harness}"
            );
        }
    }

    #[test]
    fn a_value_the_user_changed_survives_the_uninstall() {
        let env = Env::new("uninstall-changed");
        env.apply();
        let mut config = env.read_config();
        config["share"] = json!("manual");
        // The same rules in another order are the user's too.
        let reordered: serde_json::Map<String, Value> = config["permission"]
            .as_object()
            .unwrap()
            .iter()
            .rev()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        assert!(reordered.len() > 1);
        config["permission"] = Value::Object(reordered);
        env.write_config(&config);
        let view = preview_uninstall().expect("uninstall preview");
        let shown = lines(&view, &env.config());
        assert!(
            !shown.iter().any(|line| line.contains(" share ")
                || (line.starts_with('~') && line.contains("permission "))),
            "{shown:?}"
        );
        for line in super::removal::left_rules_lines() {
            assert!(shown.iter().any(|shown| shown == line), "{shown:?}");
        }
        assert!(shown.contains(&removed_line("opencode.json", "snapshot")));
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        let after = env.read_config();
        assert_eq!(after["share"], "manual");
        assert_eq!(
            serde_json::to_string(&after["permission"]).unwrap(),
            serde_json::to_string(&config["permission"]).unwrap()
        );
        // The agents' blocks stay with the global block they close.
        assert_eq!(
            after["agent"]["plan"]["permission"],
            config["agent"]["plan"]["permission"]
        );
        assert_eq!(
            after["agent"]["explore"]["permission"],
            config["agent"]["explore"]["permission"]
        );
        assert!(after.get("snapshot").is_none(), "{after}");
    }

    #[test]
    fn files_with_nothing_to_take_out_keep_their_bytes_through_an_uninstall() {
        let env = Env::new("uninstall-nothing");
        // The rules file is removable, so the uninstall has something to do.
        env.apply_surfaces(&["open_code_config", "open_code_rules"]);
        let mut config = env.read_config();
        for path in TEMPLATE_PATHS {
            super::removal::set_at(&mut config, path, json!("mine"));
        }
        env.write_config(&config);
        let mut tui_config: Value =
            serde_json::from_str(&fs::read_to_string(tui(&env)).unwrap()).unwrap();
        for key in TUI_KEYS {
            tui_config[key] = json!("mine");
        }
        fs::write(
            tui(&env),
            serde_json::to_string_pretty(&tui_config).unwrap(),
        )
        .unwrap();
        let bytes = (
            fs::read(env.config()).unwrap(),
            fs::read(tui(&env)).unwrap(),
        );
        let planned = plan(&env);
        assert!(planned.edits.is_empty());
        for artifact in FILES {
            assert!(planned.merged.contains(&artifact), "{artifact:?}");
        }
        let result = uninstall();
        assert!(!result.applied.is_empty(), "the rules file went");
        assert_eq!(
            (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap()
            ),
            bytes
        );
    }

    #[test]
    fn an_earlier_value_that_cannot_be_proven_is_left_by_the_uninstall() {
        for case in ["folder gone", "backup changed", "path missing"] {
            let env = Env::new("uninstall-unproven");
            let id = super::removal::write_over_users_share(&env);
            let entry = env.record().replaced["share"].clone();
            let backup = env.backup(&id);
            match case {
                "folder gone" => {
                    fs::remove_dir_all(backup.parent().unwrap().parent().unwrap()).unwrap()
                }
                "backup changed" => fs::write(&backup, r#"{"share": "auto"}"#).unwrap(),
                _ => fs::write(&backup, r#"{"snapshot": true}"#).unwrap(),
            }
            let view = preview_uninstall().expect("uninstall preview");
            let shown = lines(&view, &env.config());
            assert!(
                !shown.iter().any(|line| line.contains(" share ")),
                "{case}: {shown:?}"
            );
            let result =
                apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
            assert!(result.success, "{case}: {}", result.message);
            // The app's value stays, and the record keeps it with its pointer.
            let after = env.read_config();
            assert_eq!(after["share"], "disabled", "{case}");
            assert!(after.get("snapshot").is_none(), "{case}: {after}");
            let record = env.record();
            assert_eq!(
                record.owned_values.unwrap().keys().collect::<Vec<_>>(),
                ["share"],
                "{case}"
            );
            assert_eq!(record.replaced["share"], entry, "{case}");
        }
    }

    #[test]
    fn a_model_the_app_wrote_over_comes_back_and_one_it_added_goes() {
        let env = Env::new("uninstall-users-model");
        env.write_config(&json!({"model": "mine/large", "share": "manual"}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            None,
        )
        .expect("override");
        env.apply();
        assert!(env.record().replaced.contains_key("model"));
        let view = preview_uninstall().expect("uninstall preview");
        let shown = lines(&view, &env.config());
        assert!(shown.contains(&restored_line("model")), "{shown:?}");
        assert!(
            shown.contains(&removed_line("opencode.json", "small_model")),
            "{shown:?}"
        );
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        // The main models follow the rule of every other value.
        assert_eq!(
            env.read_config(),
            json!({
                "model": "mine/large",
                "share": "manual",
                "$schema": "https://opencode.ai/config.json",
            })
        );
        let record = env.record();
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
        assert_eq!(record.owned_values, Some(Default::default()));
        // The undo puts the app's models back, and they are the app's again.
        let undone = undo(&result);
        assert!(undone.success, "{}", undone.message);
        let after = env.read_config();
        assert_eq!(after["model"], "main/large");
        assert_eq!(after["small_model"], "main/small");
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        assert!(owned.contains_key("model") && owned.contains_key("small_model"));
        assert!(record.replaced.contains_key("model"));
        env.assert_invariant();
    }

    #[test]
    fn an_earlier_model_that_cannot_be_proven_is_left_as_the_app_set_it() {
        let env = Env::new("uninstall-users-model-unproven");
        env.write_config(&json!({"model": "mine/large", "share": "manual"}));
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            None,
            None,
        )
        .expect("override");
        let write = env.apply();
        let entry = env.record().replaced["model"].clone();
        fs::remove_dir_all(
            crate::commands::backups::backup_root()
                .unwrap()
                .join("setup")
                .join(&write.transaction_id),
        )
        .unwrap();
        uninstall();
        let after = env.read_config();
        assert_eq!(after["model"], "main/large");
        assert!(after.get("small_model").is_none(), "{after}");
        let record = env.record();
        assert_eq!(record.replaced["model"], entry);
        assert!(record.owned_values.unwrap().contains_key("model"));
    }

    #[test]
    fn under_a_record_without_per_path_fields_only_an_unchanged_playwright_entry_goes() {
        let env = Env::new("uninstall-older");
        env.apply();
        env.make_records_older();
        let installed = env.read_config();
        let tui_bytes = fs::read(tui(&env)).unwrap();
        let view = preview_uninstall().expect("uninstall preview");
        assert_eq!(
            lines(&view, &env.config()),
            [removed_line("opencode.json", "mcp.playwright")]
        );
        assert!(listed(&view.merged, &tui(&env)));
        assert!(!listed(&view.edited, &tui(&env)));
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        let mut expected = installed;
        expected["mcp"]
            .as_object_mut()
            .unwrap()
            .remove("playwright");
        assert_eq!(env.read_config(), expected);
        assert_eq!(fs::read(tui(&env)).unwrap(), tui_bytes);
        assert_eq!(env.record().owned_values, None);
    }

    #[test]
    fn a_file_without_a_record_plans_nothing_whatever_it_holds() {
        // The user's own file: the app never wrote it.
        let env = Env::new("uninstall-no-record");
        env.write_config(&users_config());
        let bytes = fs::read(env.config()).unwrap();
        let uninstall = plan(&env);
        assert!(uninstall.edits.is_empty());
        assert!(uninstall.merged.contains(&ArtifactId::OpenCodeConfig));
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
        // A file that is not even JSON plans the same.
        fs::write(env.config(), "DUMMY-NOT-JSON").unwrap();
        assert!(plan(&env).edits.is_empty());
    }

    #[test]
    fn a_file_the_app_cannot_edit_is_left_while_the_other_goes() {
        for (file, linked) in [
            ("opencode.json", false),
            ("opencode.json", true),
            ("tui.json", false),
            ("tui.json", true),
        ] {
            if linked && !cfg!(unix) {
                continue;
            }
            let env = Env::new("uninstall-refused");
            env.apply();
            let (artifact, path, other, other_artifact) = if file == "tui.json" {
                (
                    ArtifactId::OpenCodeTui,
                    tui(&env),
                    env.config(),
                    ArtifactId::OpenCodeConfig,
                )
            } else {
                (
                    ArtifactId::OpenCodeConfig,
                    env.config(),
                    tui(&env),
                    ArtifactId::OpenCodeTui,
                )
            };
            refuse(&env, &path, linked);
            let bytes = fs::read(&path).unwrap();
            let uninstall = plan(&env);
            assert_eq!(edits(&env), [other_artifact], "{file} {linked}");
            assert!(uninstall.merged.contains(&artifact), "{file} {linked}");
            let view = preview_uninstall().expect("uninstall preview");
            let text = serde_json::to_string(&view).unwrap();
            assert!(!text.contains("DUMMY"), "{file} {linked}: {text}");
            let result =
                apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
            assert!(result.success, "{file} {linked}: {}", result.message);
            assert_eq!(fs::read(&path).unwrap(), bytes, "{file} {linked}");
            if linked {
                assert!(fs::symlink_metadata(&path).unwrap().is_symlink());
            }
            let after: Value = serde_json::from_slice(&fs::read(&other).unwrap()).unwrap();
            assert_eq!(
                after.as_object().unwrap().len(),
                1,
                "{file} {linked}: {after}"
            );
        }
    }

    #[test]
    fn an_edit_between_the_preview_and_the_uninstall_is_refused() {
        for (file, name) in [
            ("opencode.json", "share"),
            ("opencode.json", "plugin"),
            ("tui.json", "theme"),
            ("tui.json", "plugin"),
        ] {
            let key = format!("{file} {name}");
            let env = Env::new("uninstall-edit");
            env.apply();
            let view = preview_uninstall().expect("uninstall preview");
            let path = if file == "tui.json" {
                tui(&env)
            } else {
                env.config()
            };
            let mut edited: Value =
                serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            edited[name] = json!("DUMMY-EDIT-4c1");
            fs::write(&path, serde_json::to_string_pretty(&edited).unwrap()).unwrap();
            let bytes = fs::read(env.config()).unwrap();
            let tui_bytes = fs::read(tui(&env)).unwrap();
            let error =
                apply_uninstall(view.plan_fingerprint, view.preview_token).expect_err("refused");
            assert!(
                error.contains("installed files changed since preview"),
                "{key}: {error}"
            );
            assert!(!error.contains("DUMMY"));
            assert_eq!(fs::read(env.config()).unwrap(), bytes, "{key}");
            assert_eq!(fs::read(tui(&env)).unwrap(), tui_bytes, "{key}");
        }
    }

    #[test]
    fn uninstall_takes_the_apps_models_out_and_leaves_the_schema() {
        let env = Env::new("uninstall-models");
        crate::commands::update_opencode_model_selection(
            "main/large".into(),
            "main/small".into(),
            Some("cheap/fast".into()),
            None,
        )
        .expect("override");
        env.apply();
        uninstall();
        assert_eq!(
            env.read_config(),
            json!({"$schema": "https://opencode.ai/config.json"})
        );
    }

    #[test]
    fn after_an_uninstall_the_record_owns_nothing_it_took_out_and_keeps_its_backups() {
        let env = Env::new("uninstall-record");
        env.write_config(&users_config());
        let first = env.apply();
        uninstall();
        let record = env.record();
        let owned = record.owned_values.clone().expect("per-path fields stay");
        assert!(owned.is_empty(), "{owned:?}");
        assert!(record.replaced.is_empty(), "{:?}", record.replaced);
        assert!(record.after_removal);
        assert_eq!(
            Some(record.hash.clone()),
            crate::setup_fingerprint::artifact_installed_managed_digest(
                &ArtifactId::OpenCodeConfig,
                &env.ws,
                &env.home
            )
            .ok()
        );
        let tui_record = env.record_of(&ArtifactId::OpenCodeTui).expect("tui record");
        assert_eq!(tui_record.owned_values, Some(Default::default()));
        // No backup folder is removed.
        assert!(env.backup(&first.transaction_id).is_file());
        env.assert_invariant();
    }

    #[test]
    fn an_install_after_an_uninstall_is_a_first_install_whatever_the_user_changed() {
        let env = Env::new("uninstall-reinstall");
        env.write_config(&users_config());
        env.apply();
        uninstall();
        // The user changes a value the uninstall gave back.
        let mut config = env.read_config();
        config["share"] = json!("auto");
        env.write_config(&config);
        // `Env::apply` asserts that the preview has no conflict.
        let again = env.apply();
        assert_eq!(env.read_config()["share"], "disabled");
        let record = env.record();
        assert!(!record.after_removal);
        let entry = &record.replaced["share"];
        assert_eq!(entry.transaction, again.transaction_id);
        assert_eq!(entry.digest, super::replaced_values::digest(&json!("auto")));
        // The next uninstall gives the newer value back.
        uninstall();
        assert_eq!(env.read_config()["share"], "auto");
    }

    #[test]
    fn the_undo_of_an_uninstall_puts_the_apps_values_back_and_owns_them_again() {
        let env = Env::new("uninstall-undo");
        env.write_config(&users_config());
        env.apply();
        let files = (
            fs::read(env.config()).unwrap(),
            fs::read(tui(&env)).unwrap(),
        );
        let known = per_path(&env);
        assert!(!env.record().replaced.is_empty());
        let result = uninstall();
        let rolled = undo(&result);
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(
            (
                fs::read(env.config()).unwrap(),
                fs::read(tui(&env)).unwrap()
            ),
            files
        );
        assert_eq!(per_path(&env), known);
        for artifact in FILES {
            assert!(!env.record_of(&artifact).expect("record").after_removal);
        }
        env.assert_invariant();
    }

    #[test]
    fn an_edit_after_the_uninstall_refuses_its_undo_and_the_next_install_goes_through() {
        let env = Env::new("uninstall-edit-after");
        env.write_config(&users_config());
        env.apply();
        let result = uninstall();
        // The user changes a value the uninstall gave back, then asks for the undo.
        let mut config = env.read_config();
        config["share"] = json!("auto");
        env.write_config(&config);
        let bytes = fs::read(env.config()).unwrap();
        let rolled = undo(&result);
        assert!(!rolled.success, "{}", rolled.message);
        assert!(
            rolled.message.contains("changed since apply"),
            "{}",
            rolled.message
        );
        assert!(!format!("{} {:?}", rolled.message, rolled.failed).contains("DUMMY"));
        // The undo is refused as a whole: the edit stays, and nothing else comes back either.
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
        let after: Value = serde_json::from_slice(&fs::read(tui(&env)).unwrap()).unwrap();
        assert_eq!(after, only_schema("tui"));
        // The record still says the file is as a removal left it, so an install is planned as a
        // first install: no conflict, and the review names the edit it goes over.
        assert!(env.record().after_removal);
        let plan = crate::commands::setup::preview_setup(vec!["open_code_config".to_string()])
            .expect("preview");
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let lines: Vec<&String> = plan.operations.iter().flat_map(|op| &op.details).collect();
        assert!(
            lines.iter().any(|line| line.as_str()
                == "~ opencode.json share (now \"auto\"; becomes \"disabled\")"),
            "{lines:?}"
        );
        assert_eq!(
            fs::read(env.config()).unwrap(),
            bytes,
            "a preview writes nothing"
        );
    }

    #[test]
    fn no_value_of_the_file_or_a_backup_leaves_it_through_an_uninstall() {
        let env = Env::new("uninstall-secrecy");
        let users = users_config();
        env.write_config(&users);
        env.apply();
        let mut shown: Vec<String> = Vec::new();
        let view = preview_uninstall().expect("uninstall preview");
        shown.push(serde_json::to_string(&view).unwrap());
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        shown.push(format!(
            "{} {:?} {:?}",
            result.message, result.applied, result.manual_steps
        ));
        shown.push(fs::read_to_string(manifest_path_of(&result.transaction_id)).unwrap());
        shown.push(env.state_text());
        // The user's values are in the file again: the point is where else.
        assert_eq!(
            at(&env.read_config(), "mcp.playwright"),
            at(&users, "mcp.playwright")
        );
        let rolled = undo(&result);
        assert!(rolled.success, "{}", rolled.message);
        shown.push(format!(
            "{} {:?} {:?}",
            rolled.message, rolled.rolled_back, rolled.failed
        ));
        shown.push(fs::read_to_string(manifest_path_of(&result.transaction_id)).unwrap());
        shown.push(env.state_text());
        for text in &shown {
            for dummy in DUMMIES {
                assert!(!text.contains(dummy), "{dummy} in {text}");
            }
        }
    }
}

/// What a regular write does with a model the app wrote once no override sets it any more: the
/// app's model goes, or the user's earlier one comes back, by the rule of the removal of the app's
/// values. Real previews, applies and undos against a temp HOME.
mod stale_models {
    use std::fs;

    use serde_json::{json, Value};

    use super::removal::{preview, restored_line, review, set_target, undo};
    use super::replaced_values::{crash_and_recover, digest, Crash, Env};
    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{apply_setup, apply_uninstall, preview_uninstall};

    const SURFACE: &str = "open_code_config";

    fn set_override(main: &str, small: &str, subagent: Option<&str>) {
        crate::commands::update_opencode_model_selection(
            main.into(),
            small.into(),
            subagent.map(String::from),
            None,
        )
        .expect("override");
    }

    fn reset() {
        crate::commands::reset_opencode_model_selection().expect("reset");
    }

    /// The line of a model the write takes out, as the review of an update words a removed key.
    fn taken_out(path: &str, model: &str) -> String {
        format!("~ opencode.json {path} (now \"{model}\"; removed)")
    }

    fn keys(config: &Value) -> Vec<String> {
        config.as_object().unwrap().keys().cloned().collect()
    }

    fn rollback(id: &str) -> crate::commands::setup::SetupResult {
        crate::commands::setup::rollback_setup_transaction(id.to_string(), false).expect("undo")
    }

    fn transaction_folder(id: &str) -> std::path::PathBuf {
        crate::commands::backups::backup_root()
            .unwrap()
            .join("setup")
            .join(id)
    }

    /// A user's file with their own main models and a role model, an override over all of them,
    /// and the first install: the record points to each earlier model.
    fn override_over_the_users_models(label: &str) -> (Env, String) {
        let env = Env::new(label);
        env.write_config(&json!({
            "model": "mine/large",
            "provider": {"mine": {}},
            "agent": {"inspector": {"model": "mine/pin", "description": "mine"}},
            "small_model": "mine/small",
        }));
        set_override("main/large", "main/small", Some("cheap/fast"));
        let write = env.apply();
        let record = env.record();
        for path in ["model", "small_model", "agent.inspector.model"] {
            assert!(record.replaced.contains_key(path), "{path}");
        }
        (env, write.transaction_id)
    }

    #[test]
    fn a_cleared_override_takes_the_apps_models_out_and_a_new_override_is_no_conflict() {
        let env = Env::new("stale-added");
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/large", "main/small", Some("cheap/fast"));
        env.apply();
        reset();
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let lines = review(&plan);
        for line in [
            taken_out("model", "main/large"),
            taken_out("small_model", "main/small"),
            taken_out("agent.inspector.model", "cheap/fast"),
        ] {
            assert!(lines.contains(&line), "{line}: {lines:?}");
        }
        env.apply();
        let config = env.read_config();
        assert!(config.get("model").is_none(), "{config}");
        assert!(config.get("small_model").is_none(), "{config}");
        for role in super::ROLES {
            assert!(config["agent"].get(role).is_none(), "{role}: {config}");
        }
        let owned = env.owned();
        assert!(
            !owned.iter().any(|path| path.contains("model")),
            "{owned:?}"
        );
        assert!(env.record().role_models.is_empty());
        super::assert_config_synced();
        // The cleared override is no trap: the next one is an update, not a conflict.
        set_override("other/large", "other/small", None);
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        env.apply();
        let config = env.read_config();
        assert_eq!(config["model"], "other/large");
        assert_eq!(config["small_model"], "other/small");
        super::assert_config_synced();
    }

    #[test]
    fn a_cleared_override_puts_the_users_earlier_models_back_in_place() {
        let (env, _) = override_over_the_users_models("stale-restored");
        let installed = env.read_config();
        reset();
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let lines = review(&plan);
        for path in ["model", "small_model", "agent.inspector.model"] {
            assert!(lines.contains(&restored_line(path)), "{path}: {lines:?}");
        }
        // The line of an earlier value never shows it.
        assert!(!lines.join("\n").contains("mine/"), "{lines:?}");
        env.apply();
        let config = env.read_config();
        assert_eq!(config["model"], "mine/large");
        assert_eq!(config["small_model"], "mine/small");
        assert_eq!(
            config["agent"]["inspector"],
            json!({"model": "mine/pin", "description": "mine"})
        );
        assert_eq!(
            keys(&config),
            keys(&installed),
            "the keys keep their places"
        );
        assert_eq!(
            keys(&config["agent"]["inspector"]),
            keys(&installed["agent"]["inspector"])
        );
        for role in ["repo-scout", "sentinel", "verifier", "scribe"] {
            assert!(config["agent"].get(role).is_none(), "{role}: {config}");
        }
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        for path in ["model", "small_model", "agent.inspector.model"] {
            assert!(!owned.contains_key(path), "{path} is the user's again");
            assert!(!record.replaced.contains_key(path), "{path}");
        }
        assert!(record.role_models.is_empty(), "{:?}", record.role_models);
        super::assert_config_synced();
        // A model of the user's is theirs like any other: a new override over it is the
        // conflict it was before the app ever wrote there.
        set_override("other/large", "other/small", None);
        assert!(!preview().conflicts.is_empty());
    }

    #[test]
    fn an_earlier_model_that_cannot_be_proven_is_left_and_the_role_model_goes_as_before() {
        let (env, write) = override_over_the_users_models("stale-unproven");
        fs::remove_dir_all(transaction_folder(&write)).unwrap();
        reset();
        let lines = review(&preview());
        assert!(
            !lines.iter().any(|line| line.contains(" model (")),
            "{lines:?}"
        );
        assert!(
            lines.contains(&taken_out("agent.inspector.model", "cheap/fast")),
            "{lines:?}"
        );
        env.apply();
        let config = env.read_config();
        assert_eq!(config["model"], "main/large");
        assert_eq!(config["small_model"], "main/small");
        assert_eq!(config["agent"]["inspector"], json!({"description": "mine"}));
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        assert_eq!(owned["model"], digest(&json!("main/large")));
        assert_eq!(
            record.replaced["model"].digest,
            digest(&json!("mine/large"))
        );
        super::assert_config_synced();
        // The app's model is still in the file with no override behind it: a new override is a
        // conflict, as it was for every cleared override before.
        set_override("other/large", "other/small", None);
        assert!(!preview().conflicts.is_empty());
    }

    #[test]
    fn a_model_of_unknown_origin_stays_after_the_override_is_cleared() {
        let mut env = Env::new("stale-unknown");
        env.write_config(&json!({}));
        set_override("main/one", "main/small", None);
        env.apply();
        // As a record of 2026.11.15: the first write of this version over it cannot tell whose
        // the model it goes over was.
        env.make_records_older();
        env.ship_template(|template| {
            template.insert("share".into(), json!("auto"));
        });
        set_override("main/two", "main/small", None);
        env.apply();
        assert!(env.record().origin_unknown.contains("model"));
        reset();
        super::assert_config_synced();
        assert_eq!(env.read_config()["model"], "main/two");
        // The next write records the file without the model, which stays: a new override after
        // it is the conflict a cleared override always led to.
        env.ship_template(|template| {
            template.insert("share".into(), json!("manual"));
        });
        env.apply();
        assert_eq!(env.read_config()["model"], "main/two");
        assert!(env.record().origin_unknown.contains("model"));
        set_override("main/three", "main/small", None);
        assert!(!preview().conflicts.is_empty());
    }

    #[test]
    fn under_a_record_without_per_path_fields_a_cleared_override_leaves_the_models() {
        let env = Env::new("stale-older");
        env.write_config(&json!({}));
        set_override("main/large", "main/small", None);
        env.apply();
        env.make_records_older();
        reset();
        super::assert_config_synced();
        assert_eq!(env.read_config()["model"], "main/large");
    }

    #[test]
    fn a_model_the_user_changed_after_the_reset_is_no_conflict_and_nothing_is_taken_out() {
        let env = Env::new("stale-changed");
        env.write_config(&json!({}));
        set_override("main/large", "main/small", None);
        env.apply();
        reset();
        // The user's edit of a key the record's hash covers: the record no longer proves the
        // file, so the app takes nothing out of it, and a stale model alone is no conflict.
        let edited = env.read_config_with(|config| config["model"] = json!("mine/later"));
        env.write_config(&edited);
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        super::assert_config_synced();
        let config = env.read_config();
        assert_eq!(config["model"], "mine/later");
        assert_eq!(config["small_model"], "main/small");
        let health =
            crate::commands::compute_opencode_health(&env.home, Some(&env.ws), None, [true; 3]);
        assert!(
            health.config_diverged_keys.is_empty(),
            "{:?}",
            health.config_diverged_keys
        );
    }

    #[test]
    fn a_role_model_the_user_changed_after_the_reset_leaves_the_step_for_the_others() {
        let (env, _) = override_over_the_users_models("stale-role-changed");
        reset();
        // A role model the override no longer pins is the user's to change.
        let edited = env
            .read_config_with(|config| config["agent"]["inspector"]["model"] = json!("mine/later"));
        env.write_config(&edited);
        let lines = review(&preview());
        assert!(lines.contains(&restored_line("model")), "{lines:?}");
        assert!(
            !lines
                .iter()
                .any(|line| line.contains("agent.inspector.model")),
            "{lines:?}"
        );
        env.apply();
        let config = env.read_config();
        assert_eq!(config["model"], "mine/large");
        assert_eq!(config["agent"]["inspector"]["model"], "mine/later");
        super::assert_config_synced();
    }

    #[test]
    fn the_undo_puts_the_apps_models_back_and_owns_them_again() {
        // A model the write took out.
        let env = Env::new("stale-undo-added");
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/large", "main/small", Some("cheap/fast"));
        env.apply();
        let installed = fs::read(env.config()).unwrap();
        let before = env.record();
        reset();
        let cleared = env.apply();
        let undone = undo(&cleared);
        assert!(undone.success, "{}", undone.message);
        assert_eq!(fs::read(env.config()).unwrap(), installed);
        let record = env.record();
        assert_eq!(record.owned_values, before.owned_values);
        assert_eq!(record.replaced, before.replaced);
        env.assert_invariant();
        assert!(preview().conflicts.is_empty());
        drop(env);
        // A model the write put the user's earlier one back for.
        let (env, _) = override_over_the_users_models("stale-undo-restored");
        let installed = fs::read(env.config()).unwrap();
        let before = env.record();
        reset();
        let cleared = env.apply();
        assert_eq!(env.read_config()["model"], "mine/large");
        let undone = undo(&cleared);
        assert!(undone.success, "{}", undone.message);
        assert_eq!(fs::read(env.config()).unwrap(), installed);
        let record = env.record();
        assert_eq!(record.owned_values, before.owned_values);
        assert_eq!(record.replaced, before.replaced);
        env.assert_invariant();
    }

    #[test]
    fn the_undo_beside_an_edit_leaves_the_main_models_and_the_record_owns_none() {
        let (env, _) = override_over_the_users_models("stale-undo-merge");
        reset();
        let cleared = env.apply();
        // An edit of a key the app does not manage: the undo merges instead of copying the backup.
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        let undone = undo(&cleared);
        assert!(undone.success, "{}", undone.message);
        let config = env.read_config();
        // The merge never writes a main model no override sets: the user's stay as they are.
        assert_eq!(config["model"], "mine/large");
        assert_eq!(config["small_model"], "mine/small");
        // A role model is put back as the backup held it, as before.
        assert_eq!(config["agent"]["inspector"]["model"], "cheap/fast");
        assert_eq!(config["provider"]["mine"], json!({"later": 1}));
        let record = env.record();
        let owned = record.owned_values.clone().unwrap();
        assert!(!owned.contains_key("model") && !owned.contains_key("small_model"));
        assert!(!record.replaced.contains_key("model"));
        assert_eq!(owned["agent.inspector.model"], digest(&json!("cheap/fast")));
        assert!(record.replaced.contains_key("agent.inspector.model"));
        env.assert_invariant();
        // The record the undo put back describes the file as the undo left it: the next plan is
        // the update that clears the role models again, not a conflict over the app's own undo.
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let lines = review(&plan);
        assert!(
            lines.contains(&restored_line("agent.inspector.model")),
            "{lines:?}"
        );
        assert!(
            !lines.iter().any(|line| line.contains(" model (")),
            "{lines:?}"
        );
        env.apply();
        let config = env.read_config();
        assert_eq!(config["model"], "mine/large");
        assert_eq!(config["agent"]["inspector"]["model"], "mine/pin");
        super::assert_config_synced();
    }

    #[test]
    fn the_undo_of_a_removal_beside_an_edit_puts_the_models_back_and_is_no_conflict_after() {
        let (env, _) = override_over_the_users_models("stale-removal-undo-merge");
        set_target(false);
        let removal = env.apply();
        assert_eq!(env.read_config()["model"], "mine/large");
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        let undone = undo(&removal);
        assert!(undone.success, "{}", undone.message);
        let config = env.read_config();
        // The override still sets the models, so the merge puts the app's back.
        assert_eq!(config["model"], "main/large");
        assert_eq!(config["small_model"], "main/small");
        let owned = env.record().owned_values.unwrap();
        assert!(owned.contains_key("model") && owned.contains_key("small_model"));
        env.assert_invariant();
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        set_target(true);
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
    }

    #[test]
    fn the_undo_of_a_removal_keeps_the_conflict_over_a_key_the_user_changed() {
        let env = Env::new("stale-removal-undo-users-key");
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/large", "main/small", None);
        env.apply();
        let edited = env.read_config_with(|config| config["share"] = json!("mine-later"));
        env.write_config(&edited);
        reset();
        // With the target on, the user's edit of a managed key is theirs to resolve.
        assert!(!preview().conflicts.is_empty());
        set_target(false);
        let removal = env.apply();
        assert!(env.read_config().get("model").is_none());
        let undone = undo(&removal);
        assert!(undone.success, "{}", undone.message);
        let config = env.read_config();
        assert_eq!(config["share"], "mine-later");
        assert_eq!(config["model"], "main/large");
        // The undo gave the record back as it was: it does not describe the user's edit, and
        // nothing makes that edit the app's.
        set_target(true);
        assert!(!preview().conflicts.is_empty());
    }

    #[test]
    fn a_backup_that_goes_between_the_preview_and_the_apply_refuses_the_apply() {
        let (env, write) = override_over_the_users_models("stale-fingerprint");
        reset();
        let plan = preview();
        assert!(review(&plan).contains(&restored_line("model")));
        fs::remove_dir_all(transaction_folder(&write)).unwrap();
        let bytes = fs::read(env.config()).unwrap();
        let error = apply_setup(
            vec![SURFACE.to_string()],
            false,
            plan.plan_fingerprint,
            plan.preview_token,
        )
        .expect_err("refused");
        assert!(error.contains("changed after preview"), "{error}");
        assert_eq!(fs::read(env.config()).unwrap(), bytes);
    }

    #[test]
    fn the_health_names_a_stale_model_as_the_plan_does() {
        let env = Env::new("stale-health");
        env.write_config(&json!({}));
        set_override("main/large", "main/small", None);
        env.apply();
        let health = || {
            crate::commands::compute_opencode_health(&env.home, Some(&env.ws), None, [true; 3])
                .config_diverged_keys
        };
        assert!(health().is_empty(), "{:?}", health());
        reset();
        assert_eq!(health(), ["model", "small_model"]);
        env.apply();
        assert!(health().is_empty(), "{:?}", health());
    }

    #[test]
    fn after_a_removal_the_next_write_leaves_a_model_the_removal_left() {
        let (env, _) = override_over_the_users_models("stale-after-removal");
        // The backups are away while the target goes off: the earlier models cannot be proven.
        let backups = crate::commands::backups::backup_root().unwrap();
        let away = env.base.join("backups-away");
        fs::rename(&backups, &away).unwrap();
        set_target(false);
        env.apply();
        assert_eq!(env.read_config()["model"], "main/large");
        assert!(env.record().after_removal);
        // They are back when the target goes on again, with the override cleared.
        let later = env.base.join("backups-later");
        fs::rename(&backups, &later).unwrap();
        fs::rename(&away, &backups).unwrap();
        reset();
        set_target(true);
        env.apply();
        // Planned as a first install, which takes no stale model out: the model stays, and the
        // record keeps it as the removal left it, with its earlier value.
        let config = env.read_config();
        assert_eq!(config["model"], "main/large");
        let record = env.record();
        assert!(!record.after_removal);
        assert!(record.owned_values.clone().unwrap().contains_key("model"));
        assert_eq!(
            record.replaced["model"].digest,
            digest(&json!("mine/large"))
        );
        env.assert_invariant();
        // The backup proves the earlier model again: the next update puts it back.
        let lines = review(&preview());
        assert!(lines.contains(&restored_line("model")), "{lines:?}");
        env.apply();
        assert_eq!(env.read_config()["model"], "mine/large");
        super::assert_config_synced();
    }

    #[test]
    fn the_undo_of_a_first_write_takes_the_model_out_also_after_the_override_changed() {
        let env = Env::new("stale-route-undo");
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/one", "main/small", None);
        let first = env.apply();
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        set_override("main/two", "main/small", None);
        let undone = undo(&first);
        assert!(undone.success, "{}: {:?}", undone.message, undone.failed);
        assert_eq!(
            env.read_config(),
            json!({"provider": {"mine": {"later": 1}}})
        );
        assert!(env.record_of(&ArtifactId::OpenCodeConfig).is_none());
        // So the next write finds no model of the app's to record as the user's earlier one.
        env.apply();
        assert_eq!(env.read_config()["model"], "main/two");
        assert!(!env.record().replaced.contains_key("model"));
    }

    #[test]
    fn the_undo_of_a_first_write_beside_an_edit_takes_the_models_it_added_out_again() {
        let env = Env::new("stale-undo-first");
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/one", "main/small", Some("cheap/fast"));
        let first = env.apply();
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        let undone = undo(&first);
        assert!(undone.success, "{}: {:?}", undone.message, undone.failed);
        assert_eq!(
            env.read_config(),
            json!({"provider": {"mine": {"later": 1}}})
        );
        assert!(env.record_of(&ArtifactId::OpenCodeConfig).is_none());
        drop(env);
        // A model of the user's that the write went over comes back.
        let (env, write) = override_over_the_users_models("stale-undo-first-users");
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        let undone = rollback(&write);
        assert!(undone.success, "{}: {:?}", undone.message, undone.failed);
        let config = env.read_config();
        assert_eq!(config["model"], "mine/large");
        assert_eq!(config["small_model"], "mine/small");
        assert_eq!(config["agent"]["inspector"]["model"], "mine/pin");
    }

    #[test]
    fn the_recovery_of_an_interrupted_first_write_takes_the_model_it_added_out() {
        let env = Env::new("stale-undo-unrecorded");
        // Another surface first, so the snapshot is a state without the record.
        env.apply_surfaces(&["open_code_rules"]);
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/one", "main/small", None);
        let first = env.apply();
        let edited =
            env.read_config_with(|config| config["provider"]["mine"] = json!({"later": 1}));
        env.write_config(&edited);
        // As a crash right after the write of `opencode.json`: no digest of its output was saved,
        // and the state is the one from before the transaction.
        let path = super::replaced_values::manifest_path_of(&first.transaction_id);
        let mut manifest: Value =
            serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        manifest["transaction_status"] = json!("applying");
        fs::write(
            crate::managed_state::managed_state_path(&env.ws),
            fs::read(path.with_file_name("managed-state.previous.json")).unwrap(),
        )
        .unwrap();
        let wanted = serde_json::to_value(ArtifactId::OpenCodeConfig).unwrap();
        for op in manifest["operations"].as_array_mut().unwrap() {
            if op["artifact"] == wanted {
                let op = op.as_object_mut().unwrap();
                op.insert("apply_status".into(), json!("in_flight"));
                op.insert("validation_status".into(), json!("pending"));
                op.remove("post_apply_digest");
                op.remove("post_apply_full_digest");
                op.remove("post_apply_ordered_digest");
            }
        }
        fs::write(&path, manifest.to_string()).unwrap();
        let _ = apply_setup(vec![SURFACE.to_string()], false, None, None);
        let manifest: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let op = manifest["operations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|op| op["artifact"] == wanted)
            .unwrap();
        assert_eq!(op["rollback_status"], "restored", "{manifest}");
        assert_eq!(
            env.read_config(),
            json!({"provider": {"mine": {"later": 1}}})
        );
    }

    #[test]
    fn a_role_model_only_the_per_path_record_proves_comes_back_and_every_reader_agrees() {
        let (env, _) = override_over_the_users_models("stale-role-disagree");
        // The record loses its role models: by them the pins are the user's, by the per-path
        // fields the app's.
        let mut state = crate::managed_state::read_managed_state(&env.ws).unwrap();
        for record in &mut state.artifacts {
            record.role_models.clear();
        }
        crate::managed_state::write_managed_state_atomic(&env.ws, &state).unwrap();
        reset();
        let plan = preview();
        assert!(plan.conflicts.is_empty(), "{:?}", plan.conflicts);
        let lines = review(&plan);
        for path in ["model", "small_model", "agent.inspector.model"] {
            assert!(lines.contains(&restored_line(path)), "{path}: {lines:?}");
        }
        let health =
            crate::commands::compute_opencode_health(&env.home, Some(&env.ws), None, [true; 3]);
        assert_eq!(
            health.config_diverged_keys,
            ["agent.inspector.model", "model", "small_model"]
        );
        env.apply();
        let config = env.read_config();
        assert_eq!(config["agent"]["inspector"]["model"], "mine/pin");
        // The other pins are not proven the app's by the role models: they stay.
        assert_eq!(config["agent"]["scribe"]["model"], "cheap/fast");
        super::assert_config_synced();
        let health =
            crate::commands::compute_opencode_health(&env.home, Some(&env.ws), None, [true; 3]);
        assert!(
            health.config_diverged_keys.is_empty(),
            "{:?}",
            health.config_diverged_keys
        );
    }

    #[test]
    fn a_stale_model_equal_to_the_users_earlier_one_stays_and_is_no_change() {
        let env = Env::new("stale-equal");
        env.write_config(&json!({"model": "mine/large"}));
        set_override("main/large", "", None);
        env.apply();
        assert!(env.record().replaced.contains_key("model"));
        // The override now names the model the user had.
        set_override("mine/large", "", None);
        env.apply();
        reset();
        super::assert_config_synced();
        assert_eq!(env.read_config()["model"], "mine/large");
    }

    /// The one way an earlier override of the app's ends up recorded as the user's earlier
    /// model: a first write whose rollback kept the file leaves no record, and the next write
    /// goes over the model without one. An uninstall then puts that model back. Pinned as it
    /// is; the release notes say so.
    #[test]
    fn an_override_left_by_a_kept_first_write_is_recorded_as_the_users_model() {
        let env = Env::new("stale-route-kept");
        // Another surface first, so the snapshot is a state without the record.
        env.apply_surfaces(&["open_code_rules"]);
        env.write_config(&json!({"provider": {"mine": {}}}));
        set_override("main/one", "main/small", None);
        let first = env.apply();
        let edited = env.read_config_with(|config| config["snapshot"] = json!(false));
        env.write_config(&edited);
        crash_and_recover(
            &env,
            &first,
            Crash::AfterStateWrite,
            &ArtifactId::OpenCodeConfig,
        );
        assert!(env.record_of(&ArtifactId::OpenCodeConfig).is_none());
        assert_eq!(env.read_config()["model"], "main/one");
        set_override("main/two", "main/small", None);
        env.apply();
        assert_eq!(
            env.record().replaced["model"].digest,
            digest(&json!("main/one"))
        );
        let view = preview_uninstall().expect("uninstall preview");
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert_eq!(env.read_config()["model"], "main/one");
    }
}
