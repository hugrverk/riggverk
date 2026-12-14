//! Contract for the folder an import was read from when that folder is an agent's own skills
//! folder (`~/.claude/skills/foo`): it stays the user's. The app copies the skill to the other
//! agents and never writes, adopts or removes a file in the original folder, also after Disable,
//! Remove import or an uninstall, and also where an earlier version already recorded it.
//!
//! Drives the real import, preview, apply, rollback and uninstall against a temp HOME and data
//! folder; never touches the real profile.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::MutexGuard;

    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{apply_uninstall, preview_uninstall, rollback_setup_transaction};
    use crate::commands::{
        apply_setup, commit_skill_import, preview_setup, preview_skill_import,
        remove_imported_skill, set_skills_enabled,
    };
    use crate::managed_state::{artifact_identity, read_managed_state, write_managed_state_atomic};
    use crate::setup_lifecycle::SetupSurfaceId;
    use crate::skill_roots::SkillRoot;
    use crate::test_env::{guard, guard::EnvRestore, set_test_user_dirs};

    const FOO: &str = "---\nname: foo\ndescription: My own skill. Use when testing an import from Claude.\n---\n# Foo\n\nMine.\n";

    struct Env {
        base: PathBuf,
        home: PathBuf,
        ws: PathBuf,
        _isolated: EnvRestore,
        _restore: EnvRestore,
        _guard: MutexGuard<'static, ()>,
    }

    impl Env {
        fn new(label: &str) -> Self {
            let guard = guard::lock();
            let restore = EnvRestore::capture();
            let isolated = guard::isolate_data_location_env();
            for key in [
                "CODEX_HOME",
                "CODEX_SKILLS_PATH",
                "CURSOR_SKILLS_PATH",
                "OPENCODE_SKILLS_PATH",
                "CLAUDE_SKILLS_PATH",
            ] {
                unsafe { std::env::remove_var(key) };
            }
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let base = std::env::temp_dir().join(format!("aw-import-origin-{label}-{nanos}"));
            let home = base.join("home");
            let ws = home.join(".config/riggverk");
            fs::create_dir_all(&home).expect("home");
            set_test_user_dirs(&home);
            unsafe {
                std::env::set_var("RIGGVERK_WORKSPACE_PATH", &ws);
                std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
            }
            Self {
                base,
                home,
                ws,
                _isolated: isolated,
                _restore: restore,
                _guard: guard,
            }
        }

        fn root(&self, root: SkillRoot) -> PathBuf {
            root.path(&self.home).expect("skill root")
        }

        /// The user's own `foo` in Claude's skills folder, with a supporting file.
        fn original(&self) -> PathBuf {
            let dir = self.root(SkillRoot::Claude).join("foo");
            fs::create_dir_all(dir.join("references")).expect("original");
            fs::write(dir.join("SKILL.md"), FOO).expect("SKILL.md");
            fs::write(dir.join("references/notes.md"), "notes\n").expect("notes");
            dir
        }

        fn import(&self, path: &Path) {
            self.import_as(path, None);
        }

        /// Imports `path`, under `rename` when given (a name the bundle ships must be renamed).
        fn import_as(&self, path: &Path, rename: Option<&str>) {
            let preview = serde_json::to_value(
                preview_skill_import(vec![path.to_string_lossy().into_owned()]).expect("preview"),
            )
            .expect("JSON");
            assert_eq!(preview["candidates"][0]["problems"], serde_json::json!([]));
            let key = preview["candidates"][0]["key"]
                .as_str()
                .unwrap_or("0")
                .to_string();
            let renames = rename
                .map(|name| BTreeMap::from([(key.clone(), name.to_string())]))
                .unwrap_or_default();
            commit_skill_import(
                preview["token"].as_str().expect("token").to_string(),
                vec![key],
                renames,
                BTreeMap::new(),
            )
            .expect("commit");
        }

        /// Applies the skills surface; `None` when there is nothing to apply.
        fn update(&self) -> Option<String> {
            let surfaces = vec!["skills".to_string()];
            let plan = preview_setup(surfaces.clone()).expect("preview");
            if !plan.has_pending_changes {
                return None;
            }
            let result = apply_setup(surfaces, true, plan.plan_fingerprint, plan.preview_token)
                .expect("apply");
            assert!(result.success, "{}", result.message);
            Some(result.transaction_id)
        }

        fn pending(&self) -> bool {
            preview_setup(vec!["skills".to_string()])
                .expect("preview")
                .has_pending_changes
        }

        /// The planned operations on files in `folder`.
        fn planned_in(&self, folder: &Path) -> Vec<String> {
            crate::setup_transaction::plan_artifacts_for_surfaces(
                &[SetupSurfaceId::Skills],
                &self.ws,
                &self.home,
            )
            .expect("plan")
            .into_iter()
            .filter(|op| {
                op.artifact
                    .resolve_dest(&self.home, &self.ws)
                    .is_ok_and(|dest| dest.starts_with(folder))
            })
            .map(|op| format!("{:?} {:?}", op.kind, op.artifact))
            .collect()
        }

        fn recorded_in(&self, root: SkillRoot) -> usize {
            read_managed_state(&self.ws)
                .map(|state| {
                    state
                        .artifacts
                        .iter()
                        .filter(|record| {
                            crate::managed_bootstrap::artifact_from_identity(&record.identity)
                                .ok()
                                .and_then(|artifact| artifact.as_skill_file())
                                .is_some_and(|file| {
                                    file.root == root && file.skill.as_str() == "foo"
                                })
                        })
                        .count()
                })
                .unwrap_or(0)
        }

        /// The records 2026.12.1 wrote for the original after an import and an Update: it adopted
        /// the files there, with the digest the planner compares, like any copy equal to the source.
        fn as_2026_12_1_adopted_it(&self, original: &Path) {
            let mut state = read_managed_state(&self.ws).expect("managed state");
            for rel in ["SKILL.md", "references/notes.md"] {
                let artifact = ArtifactId::SkillFile(crate::artifact_registry::SkillFileRef {
                    root: SkillRoot::Claude,
                    skill: crate::artifact_registry::SkillName::new("foo").expect("name"),
                    rel: crate::artifact_registry::SkillRelPath::new(rel).expect("rel"),
                });
                assert!(original.join(rel).is_file());
                let identity = artifact_identity(&artifact);
                state.artifacts.retain(|record| record.identity != identity);
                state
                    .artifacts
                    .push(crate::managed_state::ManagedArtifactRecord {
                        identity,
                        hash: crate::setup_fingerprint::artifact_installed_managed_digest(
                            &artifact, &self.ws, &self.home,
                        )
                        .expect("digest"),
                        surface: Some("skills".to_string()),
                        role_models: Default::default(),
                        replaced: Default::default(),
                        origin_unknown: Default::default(),
                        after_removal: false,
                        owned_values: None,
                    });
            }
            state.artifacts.sort_by(|a, b| a.identity.cmp(&b.identity));
            write_managed_state_atomic(&self.ws, &state).expect("managed state");
            assert_eq!(self.recorded_in(SkillRoot::Claude), 2);
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn files_below(dir: &Path) -> BTreeMap<String, Vec<u8>> {
        fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Vec<u8>>) {
            let Ok(entries) = fs::read_dir(dir) else {
                return;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                let rel = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}/{name}")
                };
                if entry.path().is_dir() {
                    walk(&entry.path(), &rel, out);
                } else if let Ok(bytes) = fs::read(entry.path()) {
                    out.insert(rel, bytes);
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, "", &mut out);
        out
    }

    #[test]
    fn an_import_from_claudes_skills_folder_reaches_the_other_agents_and_leaves_the_original() {
        let env = Env::new("install");
        let original = env.original();
        let before = files_below(&original);
        env.import(&original);
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        env.update();
        assert_eq!(files_below(&original), before);
        assert_eq!(env.recorded_in(SkillRoot::Claude), 0, "nothing adopted");
        assert_eq!(
            files_below(&env.root(SkillRoot::Agents).join("foo")),
            before,
            "the other agents get the skill"
        );
        assert_eq!(env.recorded_in(SkillRoot::Agents), 2);
        assert!(!env.pending());
    }

    #[test]
    fn the_loads_view_calls_the_original_the_users_own() {
        let env = Env::new("loads");
        let original = env.original();
        env.import(&original);
        env.update();
        let sources = crate::skill_sources::SkillSources::for_workspace(&env.ws).expect("sources");
        let records = read_managed_state(&env.ws).expect("state").artifacts;
        let proof = crate::skill_loads::OwnershipProof::new(&sources, &records)
            .expect("proof")
            .with_import_origins(crate::setup_transaction::ImportOrigins::of(
                &sources, &env.home,
            ));
        let loads = crate::skill_loads::effective_skill_loads(
            &env.home,
            &crate::agent_targets::default_enabled_harness_ids(),
            &crate::skill_loads::FolderPaths::resolve(&env.home),
            &proof,
            None,
        );
        let copies = serde_json::to_value(&loads).expect("JSON").to_string();
        let value = serde_json::to_value(&loads).expect("JSON");
        let foo: Vec<(String, String)> = value["harnesses"]
            .as_array()
            .expect("harnesses")
            .iter()
            .flat_map(|harness| harness["skills"].as_array().cloned().unwrap_or_default())
            .filter(|skill| skill["name"] == "foo")
            .flat_map(|skill| skill["copies"].as_array().cloned().unwrap_or_default())
            .map(|copy| {
                (
                    copy["path"].as_str().unwrap_or_default().to_string(),
                    copy["owner"].as_str().unwrap_or_default().to_string(),
                )
            })
            .collect();
        assert!(!foo.is_empty(), "{copies}");
        // OpenCode and Cursor read both folders: the original and the app's copy are one skill
        // twice, byte for byte, which is no duplicate of the user's to look at.
        assert_eq!(
            value["foreign_duplicates"],
            serde_json::json!([]),
            "{copies}"
        );
        for (path, owner) in &foo {
            let expected = if path.contains(".claude/skills") {
                "foreign"
            } else {
                "aw"
            };
            assert_eq!(owner, expected, "{path}: {copies}");
        }
    }

    #[test]
    fn disable_remove_import_and_uninstall_never_take_the_original() {
        let env = Env::new("removals");
        let original = env.original();
        let before = files_below(&original);
        env.import(&original);
        env.update();

        set_skills_enabled(vec!["foo".to_string()], false).expect("disable");
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        env.update();
        assert_eq!(files_below(&original), before);
        assert!(!env.root(SkillRoot::Agents).join("foo").exists());
        set_skills_enabled(vec!["foo".to_string()], true).expect("enable");
        env.update();

        remove_imported_skill("foo".into()).expect("remove import");
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        let removal = env.update().expect("the other agents' copies go");
        assert_eq!(files_below(&original), before);
        assert!(!env.root(SkillRoot::Agents).join("foo").exists());
        let undone = rollback_setup_transaction(removal, false).expect("undo");
        assert!(undone.success, "{}", undone.message);
        assert_eq!(files_below(&original), before);

        let view = preview_uninstall().expect("uninstall preview");
        // The app's copies of foo in the other agents go; the original never does.
        assert!(
            !view
                .removable
                .iter()
                .any(|item| item.label.starts_with("Skill foo/")
                    && item.label.ends_with("in ~/.claude/skills")),
            "{:?}",
            view.removable
                .iter()
                .map(|item| &item.label)
                .collect::<Vec<_>>()
        );
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert_eq!(
            files_below(&original),
            before,
            "uninstall leaves the original"
        );
    }

    #[test]
    fn an_original_2026_12_1_already_adopted_is_left_from_the_first_update_on() {
        let env = Env::new("upgrade");
        let original = env.original();
        let before = files_below(&original);
        env.import(&original);
        env.update();
        env.as_2026_12_1_adopted_it(&original);

        // The first plain Update after the upgrade: nothing to do, nothing taken.
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        assert!(!env.pending());
        env.update();
        assert_eq!(files_below(&original), before);

        // Every way out leaves it.
        set_skills_enabled(vec!["foo".to_string()], false).expect("disable");
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        env.update();
        assert_eq!(files_below(&original), before);
        set_skills_enabled(vec!["foo".to_string()], true).expect("enable");
        env.update();
        remove_imported_skill("foo".into()).expect("remove import");
        env.update();
        assert_eq!(files_below(&original), before);
        let view = preview_uninstall().expect("uninstall preview");
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert_eq!(files_below(&original), before);
    }

    #[test]
    fn a_loose_skill_md_and_a_folder_of_skills_mark_their_own_folders() {
        let env = Env::new("kinds");
        let original = env.original();
        let before = files_below(&original);
        // A loose SKILL.md: its folder is the origin.
        env.import(&original.join("SKILL.md"));
        env.update();
        assert_eq!(files_below(&original), before);
        assert_eq!(env.recorded_in(SkillRoot::Claude), 0);

        // A folder of skills: each skill's own folder is an origin, the parent is not written.
        let env = {
            drop(env);
            Env::new("collection")
        };
        let original = env.original();
        let before = files_below(&original);
        env.import(&env.root(SkillRoot::Claude));
        env.update();
        assert_eq!(files_below(&original), before);
        assert_eq!(env.recorded_in(SkillRoot::Claude), 0);
        assert!(env.root(SkillRoot::Agents).join("foo/SKILL.md").is_file());
    }

    #[test]
    fn an_import_renamed_on_the_way_in_does_not_hide_the_bundled_skill_of_the_folders_name() {
        let env = Env::new("renamed");
        // The user's own tdd in Claude's folder, imported as tdd-mine (the bundle ships tdd).
        let original = env.root(SkillRoot::Claude).join("tdd");
        fs::create_dir_all(&original).expect("original");
        fs::write(
            original.join("SKILL.md"),
            "---\nname: tdd\ndescription: My own tdd. Use when testing a rename.\n---\n# Mine\n",
        )
        .expect("SKILL.md");
        let before = files_below(&original);
        env.import_as(&original, Some("tdd-mine"));
        // The bundled tdd still meets the user's folder, as before: a conflict, not silence.
        let planned = env.planned_in(&original);
        assert!(
            planned.iter().any(|op| op.starts_with("Conflict")),
            "{planned:?}"
        );
        env.update();
        assert_eq!(files_below(&original), before);
        assert!(env
            .root(SkillRoot::Claude)
            .join("tdd-mine/SKILL.md")
            .is_file());
    }

    #[test]
    fn an_origin_folder_that_is_gone_gets_no_copy() {
        let env = Env::new("gone");
        let original = env.original();
        env.import(&original);
        env.update();
        fs::remove_dir_all(&original).expect("the user removes the original");
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        assert!(!env.pending());
        env.update();
        assert!(!original.exists(), "the app does not create a copy there");
        assert!(env.root(SkillRoot::Agents).join("foo/SKILL.md").is_file());
    }

    #[test]
    fn importing_the_name_again_from_elsewhere_releases_a_gone_original() {
        let env = Env::new("reimport-gone");
        let original = env.original();
        env.import(&original);
        env.update();
        fs::remove_dir_all(&original).expect("the user removes the original");
        remove_imported_skill("foo".into()).expect("remove import");
        env.update();
        // Removing the import alone releases nothing: still no copy there.
        assert!(!original.exists());
        let dir = env.home.join("Downloads/foo");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("SKILL.md"), FOO).expect("SKILL.md");
        env.import(&dir);
        env.update();
        assert!(
            original.join("SKILL.md").is_file(),
            "Claude gets the new import"
        );
        assert_eq!(env.recorded_in(SkillRoot::Claude), 1);
    }

    #[test]
    fn importing_the_name_again_meets_an_original_still_there_as_a_conflict() {
        let env = Env::new("reimport-there");
        let original = env.original();
        env.import(&original);
        env.update();
        env.as_2026_12_1_adopted_it(&original);
        let before = files_below(&original);
        let dir = env.home.join("Downloads/foo");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(
            dir.join("SKILL.md"),
            "---\nname: foo\ndescription: Another foo. Use when testing a re-import.\n---\n# Other\n",
        )
        .expect("SKILL.md");
        env.import(&dir);
        // The record 2026.12.1 wrote proves nothing: a conflict, never a silent overwrite.
        let planned = env.planned_in(&original);
        assert!(
            planned.iter().any(|op| op.starts_with("Conflict")),
            "{planned:?}"
        );
        assert!(
            !planned.iter().any(|op| op.starts_with("Update")),
            "{planned:?}"
        );
        env.update();
        assert_eq!(files_below(&original), before);
    }

    #[test]
    fn plan_status_health_and_choices_agree_on_an_edited_and_a_gone_original() {
        let env = Env::new("agree");
        let original = env.original();
        env.import(&original);
        env.update();
        env.as_2026_12_1_adopted_it(&original);
        let agree = |label: &str| {
            assert_eq!(env.planned_in(&original), Vec::<String>::new(), "{label}");
            assert!(!env.pending(), "{label}");
            let status =
                crate::commands::setup::get_installation_status(vec!["skills".to_string()])
                    .expect("status");
            let skills = status
                .surfaces
                .iter()
                .find(|surface| surface.surface == SetupSurfaceId::Skills)
                .expect("skills status");
            assert_eq!(
                skills.state,
                crate::installation_status::InstallationState::Current,
                "{label}: {}",
                skills.detail
            );
            let health = crate::skill_health::skill_files_status(
                &crate::skill_sources::SkillSources::for_workspace(&env.ws).expect("sources"),
                &env.home,
                &[SkillRoot::Claude],
            )
            .expect("health");
            assert!(health.is_synced(), "{label}: {health:?}");
        };
        fs::write(original.join("SKILL.md"), format!("{FOO}\nMy edit.\n")).expect("edit");
        agree("edited");
        fs::remove_dir_all(&original).expect("gone");
        agree("gone");

        // Disabled: once the other agents' copies are gone, nothing reads it as installed.
        set_skills_enabled(vec!["foo".to_string()], false).expect("disable");
        env.update();
        let choices = crate::commands::list_skill_choices(None).expect("choices");
        let foo = choices
            .disabled
            .iter()
            .find(|entry| entry.name == "foo")
            .expect("foo is disabled");
        assert!(!foo.installed, "{choices:?}");
    }

    #[test]
    fn an_import_from_elsewhere_installs_in_every_agent_as_before() {
        let env = Env::new("elsewhere");
        let dir = env.home.join("Downloads/foo");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("SKILL.md"), FOO).expect("SKILL.md");
        env.import(&dir);
        env.update();
        assert!(env.root(SkillRoot::Claude).join("foo/SKILL.md").is_file());
        assert_eq!(env.recorded_in(SkillRoot::Claude), 1);
    }

    #[test]
    fn an_import_record_the_app_cannot_read_takes_nothing() {
        let env = Env::new("unusable");
        let original = env.original();
        let before = files_below(&original);
        env.import(&original);
        env.update();
        env.as_2026_12_1_adopted_it(&original);
        fs::write(
            env.ws.join("packs/imported/.riggverk-imports.json"),
            "not json",
        )
        .expect("garbage");
        // The skills surface is unavailable, and an uninstall leaves the copies of pack skills.
        let plan = preview_setup(vec!["skills".to_string()]).expect("preview");
        assert!(!plan.has_pending_changes, "{:?}", plan.operations);
        let view = preview_uninstall().expect("uninstall preview");
        let result = apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
        assert!(result.success, "{}", result.message);
        assert_eq!(files_below(&original), before);
    }

    // ── A name the bundle ships, kept on import ──

    const OWN_TDD: &str =
        "---\nname: tdd\ndescription: My own tdd. Use when testing a bundled name.\n---\n# Mine\n";

    impl Env {
        /// The user's own `tdd` in Claude's skills folder; the bundle ships a `tdd` too.
        fn own_tdd(&self) -> PathBuf {
            let dir = self.root(SkillRoot::Claude).join("tdd");
            fs::create_dir_all(&dir).expect("own tdd");
            fs::write(dir.join("SKILL.md"), OWN_TDD).expect("SKILL.md");
            dir
        }

        fn agents_tdd(&self) -> String {
            fs::read_to_string(self.root(SkillRoot::Agents).join("tdd/SKILL.md"))
                .unwrap_or_default()
        }

        fn uninstall(&self) {
            let view = preview_uninstall().expect("uninstall preview");
            let result =
                apply_uninstall(view.plan_fingerprint, view.preview_token).expect("uninstall");
            assert!(result.success, "{}", result.message);
        }
    }

    fn preview_json(paths: &[&Path]) -> serde_json::Value {
        serde_json::to_value(
            preview_skill_import(
                paths
                    .iter()
                    .map(|path| path.to_string_lossy().into_owned())
                    .collect(),
            )
            .expect("preview"),
        )
        .expect("JSON")
    }

    #[test]
    fn a_bundled_name_kept_on_import_leaves_claudes_folder_and_waits_for_use_mine() {
        let env = Env::new("bundled-kept");
        let original = env.own_tdd();
        let before = files_below(&original);
        env.import(&original);
        let record = fs::read_to_string(env.ws.join("packs/imported/.riggverk-imports.json"))
            .expect("record");
        assert!(!record.contains("renamed_from\":\"tdd"), "{record}");

        // Shadowed: Claude keeps the user's tdd, the other agents get the bundled one.
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        env.update();
        assert_eq!(files_below(&original), before);
        assert!(!env.agents_tdd().is_empty());
        assert_ne!(env.agents_tdd(), OWN_TDD);
        assert!(!env.pending());

        // "Use mine…": the other agents get the user's tdd; Claude's folder is still left alone.
        crate::commands::prefer_pack_skill("tdd".into(), Some("imported".into()))
            .expect("use mine");
        assert_eq!(env.planned_in(&original), Vec::<String>::new());
        env.update();
        assert_eq!(env.agents_tdd(), OWN_TDD);
        assert_eq!(files_below(&original), before);

        // "Use bundled" again, then an uninstall: the original stays.
        crate::commands::prefer_pack_skill("tdd".into(), None).expect("use bundled");
        env.update();
        assert_ne!(env.agents_tdd(), OWN_TDD);
        env.uninstall();
        assert_eq!(files_below(&original), before);
    }

    #[test]
    fn use_mine_with_an_unusable_import_record_still_leaves_the_original() {
        let env = Env::new("bundled-unusable");
        let original = env.own_tdd();
        let before = files_below(&original);
        env.import(&original);
        crate::commands::prefer_pack_skill("tdd".into(), Some("imported".into()))
            .expect("use mine");
        env.update();
        assert_eq!(env.agents_tdd(), OWN_TDD);
        fs::write(
            env.ws.join("packs/imported/.riggverk-imports.json"),
            "not json",
        )
        .expect("garbage");
        // The original equals the source the app would install, but nothing proves it the app's.
        env.uninstall();
        assert_eq!(files_below(&original), before);
    }

    #[test]
    fn the_apps_own_copies_are_left_out_of_an_import_preview() {
        let env = Env::new("own-copies");
        let foo = env.original();
        env.update();
        let claude = env.root(SkillRoot::Claude);
        assert!(
            claude.join("tdd/SKILL.md").is_file(),
            "the bundle is installed"
        );

        // A folder: only the user's own skill is a candidate, and one line counts the rest.
        let preview = preview_json(&[&claude]);
        let names: Vec<&str> = preview["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .filter_map(|candidate| candidate["name"].as_str())
            .collect();
        assert_eq!(names, vec!["foo"], "{preview}");
        let problems = preview["problems"].to_string();
        assert!(problems.contains("Riggverk installed"), "{problems}");

        // A single path to a copy the app installed is not importable.
        let preview = preview_json(&[&claude.join("tdd")]);
        assert_eq!(preview["candidates"], serde_json::json!([]), "{preview}");
        assert!(preview["token"].is_null());
        assert!(
            preview["problems"]
                .to_string()
                .contains("Riggverk installed"),
            "{preview}"
        );

        // An edited copy is the user's.
        fs::write(claude.join("tdd/SKILL.md"), OWN_TDD).expect("edit");
        let preview = preview_json(&[&claude.join("tdd")]);
        assert_eq!(preview["candidates"][0]["problems"], serde_json::json!([]));

        // An origin with the bytes the app installs elsewhere is still the user's.
        env.import(&foo);
        env.update();
        let preview = preview_json(&[&foo]);
        assert_eq!(preview["candidates"][0]["status"], "unchanged", "{preview}");
        // The app's copy of that import in another agent's folder is not a source.
        let preview = preview_json(&[&env.root(SkillRoot::Agents).join("foo")]);
        assert_eq!(preview["candidates"], serde_json::json!([]), "{preview}");
    }

    #[test]
    fn a_use_when_line_for_a_name_that_lands_shadowed_is_refused_before_anything_is_written() {
        let env = Env::new("bundled-routing");
        let original = env.own_tdd();
        let preview = preview_json(&[&original]);
        let refused = commit_skill_import(
            preview["token"].as_str().expect("token").to_string(),
            vec!["0".to_string()],
            BTreeMap::new(),
            BTreeMap::from([("0".to_string(), Some("writing tests first".to_string()))]),
        )
        .expect_err("refused");
        assert!(refused.contains("Use mine"), "{refused}");
        assert!(!env.ws.join("packs/imported/skills/tdd").exists());
    }

    #[test]
    fn going_back_to_the_bundled_skill_leaves_its_routing_line_out_and_keeps_the_others() {
        let env = Env::new("bundled-routing-back");
        let original = env.own_tdd();
        env.import(&original);
        let dir = env.home.join("Downloads/foo");
        fs::create_dir_all(&dir).expect("dir");
        fs::write(dir.join("SKILL.md"), FOO).expect("SKILL.md");
        env.import(&dir);
        crate::commands::set_imported_skill_routing("foo".into(), Some("testing imports".into()))
            .expect("foo routing");
        crate::commands::prefer_pack_skill("tdd".into(), Some("imported".into()))
            .expect("use mine");
        crate::commands::set_imported_skill_routing(
            "tdd".into(),
            Some("writing tests first".into()),
        )
        .expect("tdd routing");
        crate::commands::prefer_pack_skill("tdd".into(), None).expect("use bundled");

        let library = serde_json::to_value(crate::commands::list_pack_skills().expect("packs"))
            .expect("JSON");
        let imported = library["packs"]
            .as_array()
            .expect("packs")
            .iter()
            .find(|pack| pack["name"] == "imported")
            .expect("imported pack")
            .clone();
        assert!(imported["routing_problem"].is_null(), "{imported}");
        assert_eq!(
            imported["routing"],
            serde_json::json!(["- testing imports: `foo`."]),
            "{imported}"
        );
        assert_eq!(imported["routing_left_out"], 1, "{imported}");
    }

    #[test]
    fn removing_an_import_under_a_bundled_name_gives_the_folder_back_to_the_bundled_skill() {
        let env = Env::new("bundled-removed");
        let original = env.own_tdd();
        let before = files_below(&original);
        env.import(&original);
        env.update();
        remove_imported_skill("tdd".into()).expect("remove import");
        // The user's tdd is still there: the bundled tdd meets it as a conflict, never a write.
        let planned = env.planned_in(&original);
        assert!(
            planned.iter().any(|op| op.starts_with("Conflict")),
            "{planned:?}"
        );
        env.update();
        assert_eq!(files_below(&original), before);
        // Once the user's folder is gone, Claude gets the bundled tdd again.
        fs::remove_dir_all(&original).expect("gone");
        env.update();
        let installed = fs::read_to_string(original.join("SKILL.md")).expect("bundled tdd");
        assert_ne!(installed, OWN_TDD);
        assert_eq!(installed, env.agents_tdd());
        assert!(!env.pending());
    }

    #[test]
    fn a_kept_bundled_name_is_updated_in_place_without_a_rename() {
        let env = Env::new("bundled-update");
        let original = env.own_tdd();
        env.import(&original);
        fs::write(original.join("SKILL.md"), format!("{OWN_TDD}\nMore.\n")).expect("edit");
        let preview = preview_json(&[&original]);
        assert_eq!(preview["candidates"][0]["status"], "update", "{preview}");
        env.import(&original);
        assert_eq!(
            fs::read_to_string(env.ws.join("packs/imported/skills/tdd/SKILL.md")).expect("tdd"),
            format!("{OWN_TDD}\nMore.\n")
        );
    }
}
