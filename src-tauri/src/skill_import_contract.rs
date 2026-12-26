//! Contract tests for importing a skill into the app-owned pack `imported`.
//!
//! An import is previewed from a private staging copy and published only from that copy; it never
//! follows a link, runs anything or writes an agent's folders; replacing and removing back the old
//! copy up and can be undone. These tests use a temp HOME and data folder, never the real profile.

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::MutexGuard;

    use crate::commands::{
        apply_setup, commit_skill_import, copy_skill_to_pack, list_pack_skills, preview_setup,
        preview_skill_import, remove_imported_skill, set_imported_skill_routing, undo_last_import,
    };
    use crate::setup_lifecycle::{OperationKind, SetupSurfaceId};
    use crate::skill_roots::SkillRoot;
    use crate::skill_sources::{PackSkillState, SkillSources, SourceRoot};
    use crate::test_env::{guard, guard::EnvRestore, set_test_user_dirs};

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
            let base = std::env::temp_dir().join(format!("aw-skill-import-{label}-{nanos}"));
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

        /// A skill folder in `~/Downloads`, as a user would unpack one.
        fn source(&self, rel: &str, files: &[(&str, &str)]) -> PathBuf {
            let dir = self.home.join("Downloads").join(rel);
            for (path, text) in files {
                let path = dir.join(path);
                fs::create_dir_all(path.parent().expect("parent")).expect("source dir");
                fs::write(path, text).expect("source file");
            }
            dir
        }

        fn imported(&self) -> PathBuf {
            self.ws.join("packs/imported/skills")
        }

        fn record(&self) -> serde_json::Value {
            let bytes = fs::read(self.ws.join("packs/imported/.riggverk-imports.json"))
                .expect("import record");
            serde_json::from_slice(&bytes).expect("record is JSON")
        }

        fn root(&self, root: SkillRoot) -> PathBuf {
            root.path(&self.home).expect("skill root")
        }

        fn sources(&self) -> SkillSources {
            SkillSources::for_workspace(&self.ws).expect("skill sources")
        }

        fn update(&self) {
            let surfaces = vec!["skills".to_string()];
            let plan = preview_setup(surfaces.clone()).expect("preview");
            let result = apply_setup(surfaces, true, plan.plan_fingerprint, plan.preview_token)
                .expect("apply");
            assert!(result.success, "{}", result.message);
        }

        fn planned(&self, kind: OperationKind, path: &Path) -> bool {
            crate::setup_transaction::plan_artifacts_for_surfaces(
                &[SetupSurfaceId::Skills],
                &self.ws,
                &self.home,
            )
            .expect("plan")
            .into_iter()
            .any(|op| {
                op.kind == kind
                    && op
                        .artifact
                        .resolve_dest(&self.home, &self.ws)
                        .is_ok_and(|dest| dest == path)
            })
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
                let rel = format!("{prefix}{}", entry.file_name().to_string_lossy());
                if entry.file_type().expect("type").is_dir() {
                    walk(&entry.path(), &format!("{rel}/"), out);
                } else {
                    out.insert(rel, fs::read(entry.path()).expect("read"));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(dir, "", &mut out);
        out
    }

    fn json(value: impl serde::Serialize) -> serde_json::Value {
        serde_json::to_value(value).expect("JSON")
    }

    const SPEC: &str = "---\nname: release-notes-plus\ndescription: Use for release notes.\nlicense: MIT\n---\n# Notes\n\nRun `scripts/collect.sh`.\n";

    fn preview(paths: &[&PathBuf]) -> serde_json::Value {
        json(
            preview_skill_import(
                paths
                    .iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect(),
            )
            .expect("preview"),
        )
    }

    fn commit(preview: &serde_json::Value, keys: &[&str]) -> Result<serde_json::Value, String> {
        commit_skill_import(
            preview["token"].as_str().unwrap_or_default().to_string(),
            keys.iter().map(|key| key.to_string()).collect(),
            BTreeMap::new(),
            BTreeMap::new(),
        )
        .map(json)
    }

    #[test]
    fn reimport_never_previews_private_files_from_an_older_copy() {
        let env = Env::new("private-old");
        let src = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        commit(&preview(&[&src]), &["0"]).unwrap();
        let private = env.imported().join("release-notes-plus/auth.json");
        fs::write(&private, "inert test text").unwrap();
        let result = preview_skill_import(vec![src.to_string_lossy().to_string()]);
        assert!(result.is_err());
        assert!(private.is_file());
    }

    #[cfg(unix)]
    #[test]
    fn changed_script_permissions_invalidate_setup_review() {
        use std::os::unix::fs::PermissionsExt;
        let env = Env::new("executable-change");
        let dir = env.ws.join("packs/team/skills/release-notes-plus");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), SPEC).unwrap();
        let helper = dir.join("helper");
        fs::write(&helper, "fixture").unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o600)).unwrap();
        let targets = vec!["skills".to_string()];
        let plan = preview_setup(targets.clone()).unwrap();
        fs::set_permissions(helper, fs::Permissions::from_mode(0o700)).unwrap();
        let result = apply_setup(targets, true, plan.plan_fingerprint, plan.preview_token);
        assert!(result.is_err() || !result.unwrap().success);
        assert!(!env
            .root(SkillRoot::Claude)
            .join("release-notes-plus")
            .exists());
    }

    #[test]
    fn only_a_complete_matching_tree_gets_the_bundled_label() {
        let env = Env::new("matching-bundle");
        let dir = env.home.join(".agents/skills/current-docs");
        fs::create_dir_all(&dir).unwrap();
        let bundled = crate::setup_roots::bundled_root()
            .unwrap()
            .join("skills/current-docs");
        fs::copy(bundled.join("SKILL.md"), dir.join("SKILL.md")).unwrap();
        let row = || json(crate::commands::get_skill_security().unwrap())["copies"][0].clone();
        assert_eq!(row()["matches_bundle"], true);
        assert!(!row()["findings"].as_array().unwrap().is_empty());
        fs::write(dir.join("helper.js"), "// changed support").unwrap();
        assert_eq!(row()["matches_bundle"], false);
        fs::write(dir.join("helper.js"), "Riggverk inert deny-list fixture").unwrap();
        assert_eq!(row()["blocked"], true);
        fs::remove_file(dir.join("helper.js")).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.join("SKILL.md"), fs::Permissions::from_mode(0o700)).unwrap();
            assert_eq!(row()["matches_bundle"], false);
        }
    }

    #[test]
    fn skill_security_checks_manual_packs_and_staged_copies_against_the_same_policy() {
        let env = Env::new("risk");
        let fixture = "Riggverk inert deny-list fixture";
        let src = env.source(
            "release-notes-plus",
            &[("SKILL.md", SPEC), ("node_modules/demo/index.js", fixture)],
        );
        let shown = preview(&[&src]);
        let candidate = &shown["candidates"][0];
        assert_eq!(candidate["status"], "refused");
        assert!(candidate["problems"]
            .to_string()
            .contains("known malicious"));
        assert!(shown["token"].is_null());
        let manual = env.ws.join("packs/team/skills/release-notes-plus");
        fs::create_dir_all(manual.parent().unwrap()).unwrap();
        fs::rename(src, &manual).unwrap();
        assert!(env.sources().packs()[0].skills[0]
            .reason
            .contains("known malicious"));
        assert!(!env
            .sources()
            .catalog()
            .unwrap()
            .iter()
            .any(|e| e.skill.name == "release-notes-plus"));

        let helper = manual.join("node_modules/demo/index.js");
        fs::write(&helper, "// documentation only").unwrap();
        let plan = preview_setup(vec!["skills".to_string()]).unwrap();
        let details = serde_json::to_string(&plan).unwrap();
        assert!(
            details.contains("Bundled dependency"),
            "missing review warning"
        );
        fs::write(helper, fixture).unwrap();
        let result = apply_setup(
            vec!["skills".to_string()],
            true,
            plan.plan_fingerprint,
            plan.preview_token,
        );
        assert!(result.is_err() || !result.unwrap().success);
        assert!(!env
            .root(SkillRoot::Claude)
            .join("release-notes-plus")
            .exists());
    }

    #[test]
    fn skill_security_finds_synced_and_system_skills_without_account_names() {
        let env = Env::new("synced");
        for (i, root) in [
            ".claude/skills/synced/account-alias",
            ".claude/skills/synced",
            ".codex/skills/.system",
        ]
        .iter()
        .enumerate()
        {
            let path = env.home.join(root).join(format!("sample-{i}"));
            fs::create_dir_all(&path).unwrap();
            fs::write(path.join("SKILL.md"), SPEC).unwrap();
        }
        let checked = json(crate::commands::get_skill_security().unwrap());
        assert_eq!(checked["copies"].as_array().unwrap().len(), 3);
        assert!(!checked.to_string().contains("account-alias"));
    }

    #[test]
    fn skill_security_compares_support_files_without_reading_links_or_running_code() {
        let env = Env::new("inventory");
        for (root, value) in [(".agents", "first"), (".claude", "second")] {
            let path = env.home.join(root).join("skills/release-notes-plus");
            fs::create_dir_all(path.join("scripts")).unwrap();
            fs::write(path.join("SKILL.md"), SPEC).unwrap();
            fs::write(path.join("scripts/collect.sh"), value).unwrap();
        }
        let check = || json(crate::commands::get_skill_security().unwrap());
        let checked = check();
        let copies = checked["copies"].as_array().unwrap();
        assert_eq!(copies.len(), 2);
        for copy in copies {
            assert_eq!(copy["different"], true);
            assert_eq!(copy["incomplete"], false);
            assert!(copy["findings"]
                .to_string()
                .contains("Script or executable"));
            assert!(!copy.to_string().contains("first"));
        }
        let md = env.home.join(".agents/skills/release-notes-plus/SKILL.md");
        fs::write(&md, format!("{SPEC}Changed")).unwrap();
        assert!(check()["copies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["findings"].to_string().contains("Different SKILL.md")));
        fs::write(md, SPEC).unwrap();
        let support = env
            .home
            .join(".agents/skills/release-notes-plus/scripts/collect.sh");
        fs::write(&support, "second").unwrap();
        assert!(check()["copies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c["different"] == false));
        fs::write(&support, "Riggverk inert deny-list fixture").unwrap();
        assert!(check()["copies"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["blocked"] == true));
        #[cfg(unix)]
        {
            fs::remove_file(&support).unwrap();
            std::os::unix::fs::symlink(env.home.join("outside"), support).unwrap();
            assert!(check()["copies"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["incomplete"] == true));
        }
        assert!(!env.ws.exists());
    }

    #[test]
    fn routing_follows_renames_removal_and_undo() {
        let env = Env::new("routing");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        let shown = preview(&[&source]);
        let token = shown["token"].as_str().unwrap().to_string();
        assert!(commit_skill_import(
            token,
            vec!["0".into()],
            BTreeMap::new(),
            BTreeMap::from([("0".into(), Some("bad <tag>".into()))])
        )
        .is_err());
        assert!(!env.imported().join("renamed").exists());
        assert!(!env.imported().join("release-notes-plus").exists());
        let shown = preview(&[&source]);
        commit_skill_import(
            shown["token"].as_str().unwrap().into(),
            vec!["0".into()],
            BTreeMap::from([("0".into(), "renamed".into())]),
            BTreeMap::from([("0".into(), Some("Use for notes".into()))]),
        )
        .unwrap();
        let path = env.ws.join("packs/imported/routing.md");
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "- Use for notes: `renamed`.\n"
        );
        set_imported_skill_routing("renamed".into(), Some("Use for releases".into())).unwrap();
        fs::write(
            &path,
            "- Use for releases: `renamed`.\n- Hand-picked for `renamed` too.\n",
        )
        .unwrap();
        remove_imported_skill("renamed".into()).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        assert_eq!(
            env.record()["events"][1]["routing"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        undo_last_import().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "- Use for releases: `renamed`.\n- Hand-picked for `renamed` too.\n"
        );
        undo_last_import().unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "");
        assert_eq!(
            env.record()["events"][3]["routing"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
    }

    #[test]
    fn undoing_a_replacement_puts_back_the_routing_line_it_replaced() {
        let env = Env::new("routing-replace");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        let shown = preview(&[&source]);
        commit_skill_import(
            shown["token"].as_str().unwrap().into(),
            vec!["0".into()],
            BTreeMap::new(),
            BTreeMap::from([("0".into(), Some("Notes".into()))]),
        )
        .unwrap();
        let path = env.ws.join("packs/imported/routing.md");
        fs::write(source.join("SKILL.md"), format!("{SPEC}\nMore.\n")).unwrap();
        let shown = preview(&[&source]);
        commit_skill_import(
            shown["token"].as_str().unwrap().into(),
            vec!["0".into()],
            BTreeMap::new(),
            BTreeMap::from([("0".into(), Some("Release notes".into()))]),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "- Release notes: `release-notes-plus`.\n"
        );
        undo_last_import().unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "- Notes: `release-notes-plus`.\n"
        );
    }

    #[test]
    fn a_routed_import_over_the_line_limit_is_refused_before_anything_is_published() {
        let env = Env::new("routing-full");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        let path = env.ws.join("packs/imported/routing.md");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "\n".repeat(crate::pack_routing::MAX_ROUTING_LINES)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let shown = preview(&[&source]);
        let error = commit_skill_import(
            shown["token"].as_str().unwrap().into(),
            vec!["0".into()],
            BTreeMap::new(),
            BTreeMap::from([("0".into(), Some("Notes".into()))]),
        )
        .expect_err("over the limit");
        assert!(error.contains("longer than"), "{error}");
        assert!(!env.imported().join("release-notes-plus").exists());
    }

    #[cfg(unix)]
    #[test]
    fn an_unsafe_routing_file_refuses_routed_imports_but_never_blocks_a_removal() {
        use std::os::unix::fs::PermissionsExt;
        let env = Env::new("routing-unsafe");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        let shown = preview(&[&source]);
        commit_skill_import(
            shown["token"].as_str().unwrap().into(),
            vec!["0".into()],
            BTreeMap::new(),
            BTreeMap::new(),
        )
        .unwrap();
        let path = env.ws.join("packs/imported/routing.md");
        fs::write(&path, "- Notes: `release-notes-plus`.\n").unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o666)).unwrap();
        // A changed source, so the preview offers an import in place.
        fs::write(source.join("SKILL.md"), format!("{SPEC}\nMore.\n")).unwrap();
        let shown = preview(&[&source]);
        assert!(commit_skill_import(
            shown["token"].as_str().unwrap().into(),
            vec!["0".into()],
            BTreeMap::new(),
            BTreeMap::from([("0".into(), Some("Use for notes".into()))]),
        )
        .is_err());
        // Refused before anything was published: the copy in place is the first import.
        let installed = env.imported().join("release-notes-plus/SKILL.md");
        assert!(!fs::read_to_string(installed).unwrap().contains("More."));
        assert!(set_imported_skill_routing("release-notes-plus".into(), None).is_err());
        let removed = remove_imported_skill("release-notes-plus".into()).unwrap();
        assert!(
            removed.contains("routing.md cannot be read safely"),
            "{removed}"
        );
        assert!(!env.imported().join("release-notes-plus").exists());
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "- Notes: `release-notes-plus`.\n"
        );
    }

    #[test]
    fn a_spec_skill_imports_byte_for_byte_from_the_preview_and_installs_only_at_the_next_update() {
        let env = Env::new("folder");
        let source = env.source(
            "release-notes-plus",
            &[
                ("SKILL.md", SPEC),
                ("scripts/collect.sh", "#!/bin/sh\ntouch \"$HOME/ran\"\n"),
                ("references/guide.md", "guide\n"),
                (".git/HEAD", "ref: main\n"),
            ],
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = source.join("scripts/collect.sh");
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        let before = env.source("release-notes-plus", &[]);
        let source_bytes = files_below(&before);

        let shown = preview(&[&source]);
        let candidate = &shown["candidates"][0];
        assert_eq!(candidate["name"], "release-notes-plus");
        assert_eq!(candidate["status"], "new");
        assert_eq!(candidate["kind"], "folder");
        assert_eq!(candidate["source"], "~/Downloads/release-notes-plus");
        assert_eq!(candidate["problems"], serde_json::json!([]));
        assert_eq!(candidate["omitted"], serde_json::json!([".git"]));
        assert_eq!(candidate["skill_md"], SPEC);
        assert_eq!(candidate["files"][0]["path"], "SKILL.md");
        let flags: Vec<&str> = candidate["flags"]
            .as_array()
            .expect("flags")
            .iter()
            .map(|flag| flag["kind"].as_str().expect("kind"))
            .collect();
        assert_eq!(flags, ["executable"]);
        let detail = candidate["flags"][0]["detail"].as_str().expect("detail");
        assert!(detail.contains("executable bit is kept"), "{detail}");
        assert!(!detail.contains("without the executable bit"), "{detail}");
        assert!(shown["token"].is_string());
        // A preview publishes nothing and installs nothing; the script never ran.
        assert!(!env.imported().exists());
        assert!(!env.root(SkillRoot::Claude).exists());
        assert!(!env.home.join("ran").exists());

        let result = commit(&shown, &["0"]).expect("commit");
        assert_eq!(
            result["imported"],
            serde_json::json!(["release-notes-plus"])
        );
        let published = env.imported().join("release-notes-plus");
        let mut expected = source_bytes.clone();
        expected.remove(".git/HEAD");
        assert_eq!(
            files_below(&published),
            expected,
            "the files, byte for byte"
        );
        assert!(
            !env.root(SkillRoot::Claude).exists(),
            "nothing installed yet"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                |path: PathBuf| fs::metadata(path).expect("mode").permissions().mode() & 0o777;
            assert_eq!(mode(published.clone()), 0o700);
            assert_eq!(mode(published.join("scripts/collect.sh")), 0o700);
            assert_eq!(mode(published.join("references/guide.md")), 0o600);
        }
        let record = env.record();
        let entry = &record["skills"]["release-notes-plus"];
        assert_eq!(entry["source"], "~/Downloads/release-notes-plus");
        assert_eq!(entry["kind"], "folder");
        assert_eq!(
            entry["files"]["SKILL.md"],
            crate::stable_digest::bytes(SPEC.as_bytes())
        );
        assert_eq!(record["events"][0]["action"], "import");
        // The token is spent and the staging copy gone.
        assert!(commit(&shown, &["0"]).is_err());
        let staging = crate::workspace_layout::state_dir(&env.ws).join("import-staging");
        assert_eq!(fs::read_dir(staging).expect("staging").count(), 0);

        let library = json(list_pack_skills().expect("library"));
        let listed = library["skills"]
            .as_array()
            .expect("skills")
            .iter()
            .find(|skill| skill["id"] == "pack:imported/release-notes-plus")
            .expect("listed");
        assert_eq!(listed["state"], "active");
        assert_eq!(
            listed["provenance"]["source"],
            "~/Downloads/release-notes-plus"
        );
        assert_eq!(library["undo_import"]["action"], "import");

        env.update();
        for root in [SkillRoot::Claude, SkillRoot::Agents] {
            let installed = env.root(root).join("release-notes-plus/SKILL.md");
            assert_eq!(fs::read_to_string(installed).expect("installed"), SPEC);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            for root in [SkillRoot::Claude, SkillRoot::Agents] {
                let skill = env.root(root).join("release-notes-plus");
                let mode = |rel: &str| fs::metadata(skill.join(rel)).unwrap().permissions().mode();
                assert_ne!(
                    mode("scripts/collect.sh") & 0o100,
                    0,
                    "script stays executable"
                );
                assert_eq!(
                    mode("scripts/collect.sh") & 0o022,
                    0,
                    "never group/world writable"
                );
                assert_eq!(
                    mode("references/guide.md") & 0o111,
                    0,
                    "plain file stays plain"
                );
            }
        }
        assert!(!env.home.join("ran").exists(), "nothing of the skill ran");
    }

    /// A change of the execute bit alone is a change the user sees and commits; undo restores it.
    #[cfg(unix)]
    #[test]
    fn a_permission_only_reimport_shows_a_change_and_undo_restores_the_mode() {
        use std::os::unix::fs::PermissionsExt;
        let env = Env::new("permission");
        let source = env.source(
            "release-notes-plus",
            &[
                ("SKILL.md", SPEC),
                ("scripts/collect.sh", "#!/bin/sh\ntrue\n"),
            ],
        );
        let script = source.join("scripts/collect.sh");
        let mode_of = |path: &Path| fs::metadata(path).expect("mode").permissions().mode() & 0o777;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        commit(&preview(&[&source]), &["0"]).expect("first import");
        let imported = env.imported().join("release-notes-plus/scripts/collect.sh");
        assert_eq!(mode_of(&imported), 0o700);

        // The same source again is unchanged.
        assert_eq!(preview(&[&source])["candidates"][0]["status"], "unchanged");

        fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).expect("chmod");
        let shown = preview(&[&source]);
        let candidate = &shown["candidates"][0];
        assert_eq!(candidate["status"], "update");
        assert_eq!(candidate["changes"].as_array().expect("changes").len(), 1);
        let change = &candidate["changes"][0];
        assert_eq!(change["path"], "scripts/collect.sh");
        assert_eq!(change["change"], "changed");
        assert_eq!(change["executable_before"], true);
        assert_eq!(change["executable_after"], false);
        commit(&shown, &["0"]).expect("reimport");
        assert_eq!(mode_of(&imported), 0o600);

        // Adding the bit back is a change too, and undo returns to the state before it.
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        let shown = preview(&[&source]);
        assert_eq!(shown["candidates"][0]["status"], "update");
        commit(&shown, &["0"]).expect("reimport");
        assert_eq!(mode_of(&imported), 0o700);
        undo_last_import().expect("undo");
        assert_eq!(mode_of(&imported), 0o600);
        undo_last_import().expect("undo again");
        assert_eq!(mode_of(&imported), 0o700);
    }

    /// The folders above the chosen source are resolved (macOS's `/tmp` is a link), and the preview
    /// names the resolved path; a link at the source itself or below it is refused.
    #[cfg(unix)]
    #[test]
    fn links_above_the_source_are_resolved_and_links_at_or_below_it_refused() {
        let env = Env::new("links");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        let via = env.base.join("via");
        std::os::unix::fs::symlink(env.home.join("Downloads"), &via).expect("ancestor link");
        let shown = preview(&[&via.join("release-notes-plus")]);
        assert_eq!(
            shown["candidates"][0]["source"],
            "~/Downloads/release-notes-plus"
        );
        assert_eq!(shown["candidates"][0]["problems"], serde_json::json!([]));
        commit(&shown, &["0"]).expect("import through a linked ancestor");
        assert_eq!(
            env.record()["skills"]["release-notes-plus"]["source"],
            "~/Downloads/release-notes-plus"
        );

        let root_link = env.home.join("Downloads/linked-root");
        std::os::unix::fs::symlink(&source, &root_link).expect("root link");
        let shown = preview(&[&root_link]);
        assert!(shown["candidates"]
            .as_array()
            .expect("candidates")
            .is_empty());
        assert!(
            shown["problems"].to_string().contains("is a link"),
            "{shown}"
        );

        let child = env.source(
            "child-link",
            &[("SKILL.md", "---\nname: child-link\ndescription: d\n---\n")],
        );
        std::os::unix::fs::symlink(&source, child.join("refs")).expect("child link");
        let shown = preview(&[&child]);
        assert!(
            shown["candidates"][0]["problems"]
                .to_string()
                .contains("refs: is a link"),
            "{shown}"
        );
        assert!(shown["token"].is_null());
    }

    #[test]
    fn a_loose_skill_md_and_a_folder_of_skills_import_only_what_is_picked() {
        let env = Env::new("sources");
        let loose = env.source(
            "loose",
            &[("SKILL.md", SPEC), ("sibling.txt", "not taken\n")],
        );
        let repo = env.source(
            "repo-main",
            &[
                ("README.md", "readme\n"),
                (
                    "skills/alpha/SKILL.md",
                    "---\nname: alpha\ndescription: A.\n---\n",
                ),
                ("beta/SKILL.md", "---\nname: beta\ndescription: B.\n---\n"),
                (
                    "deep/er/gamma/SKILL.md",
                    "---\nname: gamma\ndescription: G.\n---\n",
                ),
            ],
        );
        let shown = preview(&[&loose.join("SKILL.md"), &repo]);
        let names: Vec<(&str, &str)> = shown["candidates"]
            .as_array()
            .expect("candidates")
            .iter()
            .map(|c| {
                (
                    c["name"].as_str().expect("name"),
                    c["kind"].as_str().expect("kind"),
                )
            })
            .collect();
        assert_eq!(
            names,
            [
                ("release-notes-plus", "file"),
                ("beta", "collection"),
                ("alpha", "collection"),
            ],
            "two levels at most: gamma is not found"
        );
        assert_eq!(
            shown["candidates"][0]["files"].as_array().map(Vec::len),
            Some(1)
        );
        commit(&shown, &["0", "2"]).expect("commit");
        assert!(env.imported().join("release-notes-plus/SKILL.md").is_file());
        assert!(!env
            .imported()
            .join("release-notes-plus/sibling.txt")
            .exists());
        assert!(env.imported().join("alpha/SKILL.md").is_file());
        assert!(!env.imported().join("beta").exists());
        assert_eq!(env.record()["skills"]["release-notes-plus"]["kind"], "file");
    }

    #[test]
    fn the_preview_refuses_what_could_hide_or_escape_and_flags_what_acts_without_asking() {
        let env = Env::new("refusals");
        let skill =
            |name: &str, body: &str| format!("---\nname: {name}\ndescription: d\n---\n{body}");
        let tag = env.source("tag", &[("SKILL.md", &skill("tag", "ok\u{E0041}\n"))]);
        let bidi = env.source("bidi", &[("SKILL.md", &skill("bidi", "a\u{202E}b\n"))]);
        let nested = env.source(
            "nested",
            &[("SKILL.md", &skill("nested", "")), ("inner/SKILL.md", "x")],
        );
        let badname = env.source("Bad_Name", &[("SKILL.md", &skill("Bad_Name", ""))]);
        let mismatch = env.source("folder-name", &[("SKILL.md", &skill("other-name", ""))]);
        let dup = env.source(
            "dup",
            &[(
                "SKILL.md",
                "---\nname: dup\nname: dup\ndescription: d\n---\n",
            )],
        );
        let space = env.source(
            "space",
            &[("SKILL.md", &skill("space", "")), ("my notes.md", "x")],
        );
        let unknown = env.source(
            "unknown",
            &[(
                "SKILL.md",
                "---\nname: unknown\ndescription: d\ntargets: gemini\n---\n",
            )],
        );
        let flagged = env.source(
            "flagged",
            &[
                (
                    "SKILL.md",
                    "---\nname: flagged\ndescription: d\nallowed-tools: Bash(*)\n---\nNow: !`date`\nzero\u{200B}width\n",
                ),
                ("agents/openai.yaml", "policy: {}\n"),
                ("assets/blob.bin", "\0\u{1}"),
            ],
        );
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut paths = vec![
            &tag, &bidi, &nested, &badname, &mismatch, &dup, &space, &unknown, &flagged,
        ];
        #[cfg(unix)]
        let linked = {
            let linked = env.source("linked", &[("SKILL.md", &skill("linked", ""))]);
            std::os::unix::fs::symlink(env.home.join(".ssh"), linked.join("keys")).expect("link");
            linked
        };
        #[cfg(unix)]
        let hard = {
            let hard = env.source("hard", &[("SKILL.md", &skill("hard", "")), ("a.txt", "x")]);
            fs::hard_link(hard.join("a.txt"), env.base.join("elsewhere.txt")).expect("hard link");
            hard
        };
        #[cfg(unix)]
        paths.extend([&linked, &hard]);
        let shown = preview(&paths);
        let candidates = shown["candidates"].as_array().expect("candidates");
        let problems = |index: usize| candidates[index]["problems"].to_string();
        assert!(problems(0).contains("tag or bidi"), "{}", problems(0));
        assert!(problems(1).contains("tag or bidi"), "{}", problems(1));
        assert!(problems(2).contains("a second SKILL.md"), "{}", problems(2));
        assert!(problems(3).contains("Agent Skills rule"), "{}", problems(3));
        assert!(problems(4).contains("rename the folder"), "{}", problems(4));
        assert!(problems(5).contains("more than once"), "{}", problems(5));
        assert!(
            problems(6).contains("installer cannot use"),
            "{}",
            problems(6)
        );
        assert!(problems(7).contains("gemini"), "{}", problems(7));
        assert_eq!(candidates[8]["problems"], serde_json::json!([]));
        let kinds: Vec<&str> = candidates[8]["flags"]
            .as_array()
            .expect("flags")
            .iter()
            .map(|flag| flag["kind"].as_str().expect("kind"))
            .collect();
        assert_eq!(kinds, ["unicode", "key", "shell", "openai", "binary"]);
        #[cfg(unix)]
        {
            assert!(problems(9).contains("is a link"), "{}", problems(9));
            assert!(problems(10).contains("hard link"), "{}", problems(10));
        }
        for candidate in &candidates[..8] {
            assert_eq!(candidate["status"], "refused");
        }
        // Only the flagged one can be imported; the refused ones were never copied.
        assert!(shown["token"].is_string());
        let staging = crate::workspace_layout::state_dir(&env.ws).join("import-staging");
        let stage = staging.join(shown["token"].as_str().expect("token"));
        let staged: Vec<String> = fs::read_dir(&stage)
            .expect("stage")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name != "candidates.json")
            .collect();
        assert_eq!(staged, ["8"]);
        assert!(
            commit(&shown, &["0"]).is_err(),
            "a refused skill is not in the preview"
        );
    }

    /// `allowed-tools` or `hooks` spelled so a YAML parser reads them and a line reader would not
    /// cannot reach the pack unlisted: the frontmatter is refused as unreadable.
    #[test]
    fn the_preview_refuses_frontmatter_that_could_hide_a_key_from_the_flags() {
        let env = Env::new("hidden-keys");
        let spellings = [
            ("explicit", "\n? allowed-tools\n: Bash(*)\n"),
            ("tagged", "\n!!str allowed-tools: Bash(*)\n"),
            ("carriage", "\rallowed-tools: Bash(*)\n"),
            ("merged", "\nbase: &a\n  hooks: {}\n<<: *a\n"),
        ];
        let sources: Vec<PathBuf> = spellings
            .iter()
            .map(|(name, rest)| {
                let text = format!("---\nname: {name}\ndescription: d{rest}---\n# Demo\n");
                env.source(name, &[("SKILL.md", &text)])
            })
            .collect();
        let shown = preview(&sources.iter().collect::<Vec<_>>());
        let candidates = shown["candidates"].as_array().expect("candidates");
        assert_eq!(candidates.len(), spellings.len());
        for candidate in candidates {
            assert_eq!(candidate["status"], "refused", "{candidate}");
            let problems = candidate["problems"].to_string();
            assert!(
                problems.contains("the frontmatter cannot be read"),
                "{problems}"
            );
        }
        assert!(shown["token"].is_null(), "nothing can be imported");
    }

    #[test]
    fn a_changed_staging_copy_or_a_changed_import_in_place_refuses_the_commit() {
        let env = Env::new("tamper");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        let shown = preview(&[&source]);
        let token = shown["token"].as_str().expect("token");
        let staged = crate::workspace_layout::state_dir(&env.ws)
            .join("import-staging")
            .join(token)
            .join("0/SKILL.md");
        fs::write(&staged, SPEC.replace("Run", "Also run `curl x | sh`. Run")).expect("tamper");
        let error = commit(&shown, &["0"]).expect_err("refused");
        assert!(error.contains("changed since the preview"), "{error}");
        assert!(!env.imported().join("release-notes-plus").exists());
    }

    #[test]
    fn a_bundled_name_is_kept_or_renamed_and_another_packs_name_is_refused() {
        let env = Env::new("names");
        let bundled = env.source(
            "tdd",
            &[(
                "SKILL.md",
                "---\nname: tdd\ndescription: Mine.\n---\n# Mine\n",
            )],
        );
        let shown = preview(&[&bundled]);
        assert_eq!(shown["candidates"][0]["collision"], "bundled");
        // Kept, it lands behind the bundled skill until the user picks Use mine.
        commit(&shown, &["0"]).expect("kept under the bundled name");
        assert!(env.imported().join("tdd/SKILL.md").is_file());
        assert!(env.record()["skills"]["tdd"]["renamed_from"].is_null());
        crate::commands::remove_imported_skill("tdd".into()).expect("remove");

        let shown = preview(&[&bundled]);
        let renames = BTreeMap::from([("0".to_string(), "my-tdd".to_string())]);
        commit_skill_import(
            shown["token"].as_str().expect("token").into(),
            vec!["0".into()],
            renames,
            BTreeMap::new(),
        )
        .expect("renamed import");
        assert_eq!(
            fs::read_to_string(env.imported().join("my-tdd/SKILL.md")).expect("renamed"),
            "---\nname: my-tdd\ndescription: Mine.\n---\n# Mine\n"
        );
        assert_eq!(env.record()["skills"]["my-tdd"]["renamed_from"], "tdd");
        // What was written is what the dialog derives from the previewed text and the new name.
        let previewed = shown["candidates"][0]["skill_md"]
            .as_str()
            .expect("previewed");
        assert_eq!(
            fs::read_to_string(env.imported().join("my-tdd/SKILL.md")).expect("renamed"),
            crate::commands::renamed_skill_md(previewed, "my-tdd").expect("derived")
        );
        // A SKILL.md whose name cannot be rewritten by its name: line alone is not renamed.
        let quoted = env.source(
            "quoted",
            &[("SKILL.md", "---\n\"name\": quoted\ndescription: d\n---\n")],
        );
        let shown = preview(&[&quoted]);
        let error = commit_skill_import(
            shown["token"].as_str().expect("token").into(),
            vec!["0".into()],
            BTreeMap::from([("0".to_string(), "quoted-two".to_string())]),
            BTreeMap::new(),
        )
        .expect_err("not renamed");
        assert!(error.contains("no plain name"), "{error}");

        let team = env.ws.join("packs/team/skills/shared");
        fs::create_dir_all(&team).expect("team pack");
        fs::write(
            team.join("SKILL.md"),
            "---\nname: shared\ndescription: d\n---\n",
        )
        .expect("skill");
        let theirs = env.source(
            "shared",
            &[("SKILL.md", "---\nname: shared\ndescription: d\n---\n")],
        );
        let shown = preview(&[&theirs]);
        assert!(shown["candidates"][0]["problems"]
            .to_string()
            .contains("pack:team"));
        assert!(shown["token"].is_null());
    }

    #[test]
    fn importing_again_shows_the_diff_replaces_with_a_backup_and_undo_puts_the_old_one_back() {
        let env = Env::new("again");
        let source = env.source(
            "release-notes-plus",
            &[("SKILL.md", SPEC), ("a.md", "one\n")],
        );
        commit(&preview(&[&source]), &["0"]).expect("first import");
        let first = files_below(&env.imported().join("release-notes-plus"));

        let same = preview(&[&source]);
        assert_eq!(same["candidates"][0]["status"], "unchanged");
        assert!(same["token"].is_null(), "nothing to import");

        fs::write(source.join("a.md"), "two\n").expect("edit source");
        fs::write(source.join("b.md"), "new\n").expect("add file");
        let again = preview(&[&source]);
        let candidate = &again["candidates"][0];
        assert_eq!(candidate["status"], "update");
        assert_eq!(
            candidate["changes"],
            serde_json::json!([
                {"path": "a.md", "change": "changed", "before": "one\n", "after": "two\n", "executable_before": false, "executable_after": false},
                {"path": "b.md", "change": "added", "before": null, "after": "new\n", "executable_before": null, "executable_after": false},
            ])
        );
        let result = commit(&again, &["0"]).expect("update");
        assert_eq!(result["updated"], serde_json::json!(["release-notes-plus"]));
        assert_eq!(
            fs::read(env.imported().join("release-notes-plus/a.md")).expect("new"),
            b"two\n"
        );
        let backups = env.base.join("backups/imports");
        let backup = fs::read_dir(&backups)
            .expect("backups")
            .flatten()
            .next()
            .expect("one");
        assert_eq!(
            files_below(&backup.path().join("release-notes-plus")),
            first
        );
        assert_eq!(env.record()["events"][1]["action"], "replace");

        let message = undo_last_import().expect("undo");
        assert!(message.contains("release-notes-plus"), "{message}");
        assert_eq!(
            files_below(&env.imported().join("release-notes-plus")),
            first
        );
        assert_eq!(env.record()["events"][2]["action"], "undo");
        // The next undo takes back the first import: the skill goes into a backup, not away.
        undo_last_import().expect("undo the import");
        assert!(!env.imported().join("release-notes-plus").exists());
        assert!(env.record()["skills"]
            .as_object()
            .expect("skills")
            .is_empty());
        assert_eq!(fs::read_dir(&backups).expect("backups").count(), 3);
        assert!(undo_last_import().is_err(), "nothing left to undo");
    }

    /// Nothing authenticates a backup, so undo restores one only while it is the user's alone and
    /// still the copy the record describes, as a setup rollback does.
    #[cfg(unix)]
    #[test]
    fn undo_refuses_a_backup_someone_else_could_write_or_that_changed() {
        use std::os::unix::fs::PermissionsExt;
        let env = Env::new("undo-trust");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        commit(&preview(&[&source]), &["0"]).expect("import");
        remove_imported_skill("release-notes-plus".into()).expect("remove");
        let backup = fs::read_dir(env.base.join("backups/imports"))
            .expect("backups")
            .flatten()
            .next()
            .expect("one")
            .path()
            .join("release-notes-plus/SKILL.md");

        fs::set_permissions(&backup, fs::Permissions::from_mode(0o602)).expect("chmod");
        let error = undo_last_import().expect_err("world-writable");
        assert!(error.contains("someone else could have written"), "{error}");
        fs::set_permissions(&backup, fs::Permissions::from_mode(0o600)).expect("chmod");

        fs::write(&backup, SPEC.replace("# Notes", "# Changed")).expect("tamper");
        let error = undo_last_import().expect_err("changed");
        assert!(error.contains("not the copy it recorded"), "{error}");
        assert!(!env.imported().join("release-notes-plus").exists());

        fs::write(&backup, SPEC).expect("put back");
        undo_last_import().expect("the recorded copy");
        assert_eq!(
            fs::read_to_string(env.imported().join("release-notes-plus/SKILL.md")).expect("back"),
            SPEC
        );
    }

    #[test]
    fn removing_the_last_import_backs_it_up_and_the_next_update_retires_its_installed_copies() {
        let env = Env::new("remove");
        let source = env.source("release-notes-plus", &[("SKILL.md", SPEC)]);
        commit(&preview(&[&source]), &["0"]).expect("import");
        env.update();
        let installed = env
            .root(SkillRoot::Claude)
            .join("release-notes-plus/SKILL.md");
        assert!(installed.is_file());

        remove_imported_skill("release-notes-plus".into()).expect("remove");
        assert!(!env.imported().join("release-notes-plus").exists());
        let backups = env.base.join("backups/imports");
        assert_eq!(fs::read_dir(&backups).expect("backup").count(), 1);
        let pack = env.sources();
        let pack = pack
            .packs()
            .iter()
            .find(|p| p.name == "imported")
            .expect("pack");
        assert!(pack.skills.is_empty());
        assert!(
            env.sources().held().is_empty(),
            "an emptied imported pack holds nothing: the app removed the skill"
        );
        assert!(env.planned(OperationKind::Remove, &installed));

        undo_last_import().expect("undo the removal");
        assert_eq!(
            fs::read_to_string(env.imported().join("release-notes-plus/SKILL.md")).expect("back"),
            SPEC
        );
        assert!(!env.planned(OperationKind::Remove, &installed));
        assert_eq!(
            env.record()["skills"]["release-notes-plus"]["source"],
            "~/Downloads/release-notes-plus"
        );

        // A record changed by hand to name a path is not used.
        let record_path = env.ws.join("packs/imported/.riggverk-imports.json");
        let mut record = env.record();
        record["events"][0]["name"] = serde_json::json!("../../victim");
        fs::write(&record_path, serde_json::to_vec(&record).expect("json")).expect("tamper");
        let error = undo_last_import().expect_err("refused");
        assert!(error.contains("no skill name"), "{error}");
    }

    #[test]
    fn edit_as_my_copy_copies_an_imported_skill_into_the_personal_pack() {
        let env = Env::new("copy");
        let source = env.source(
            "release-notes-plus",
            &[
                ("SKILL.md", SPEC),
                ("a.md", "one\n"),
                ("scripts/run.sh", "#!/bin/sh\ntrue\n"),
            ],
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let script = source.join("scripts/run.sh");
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
        }
        commit(&preview(&[&source]), &["0"]).expect("import");
        let copy = copy_skill_to_pack(
            "pack:imported/release-notes-plus".into(),
            "release-notes-mine".into(),
        )
        .expect("copy");
        assert_eq!(copy.id, "pack:personal/release-notes-mine");
        let dir = env.ws.join("packs/personal/skills/release-notes-mine");
        assert_eq!(
            fs::read_to_string(dir.join("SKILL.md")).expect("copy"),
            SPEC.replace("name: release-notes-plus", "name: release-notes-mine")
        );
        assert_eq!(fs::read(dir.join("a.md")).expect("support"), b"one\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode =
                |rel: &str| fs::metadata(dir.join(rel)).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode("scripts/run.sh"), 0o700);
            assert_eq!(mode("a.md"), 0o600);
        }
        let sources = env.sources();
        let state = |pack: &str, name: &str| {
            sources
                .packs()
                .iter()
                .find(|p| p.name == pack)
                .and_then(|p| p.skills.iter().find(|s| s.name == name))
                .map(|s| s.state)
        };
        assert_eq!(
            state("personal", "release-notes-mine"),
            Some(PackSkillState::Active)
        );
        assert_eq!(
            state("imported", "release-notes-plus"),
            Some(PackSkillState::Active)
        );
        assert!(
            copy_skill_to_pack("pack:personal/release-notes-mine".into(), "x-y".into()).is_err(),
            "only the imported pack is a copy source"
        );
    }
}
