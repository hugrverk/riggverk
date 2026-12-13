//! Contract tests for pack routing: the `routing.md` of a skill pack, rendered into the managed
//! rules block (see `pack_routing`).
//!
//! They install into a temp HOME and data folder with the real bundle, through the real preview,
//! apply, diff and rollback commands, and never touch the real profile.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::MutexGuard;

    use crate::agent_targets::HarnessId;
    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{
        apply_setup, preview_setup, rollback_setup_transaction, SetupResult,
    };
    use crate::commands::{list_pack_skills, preview_rules_diff};
    use crate::light_harness::LightHarnessId;
    use crate::pack_routing::{rules_source_text, PackRouting, SECTION_HEADING};
    use crate::rules_block::{body_digest, render_new, RulesPlan};
    use crate::setup_lifecycle::{OperationKind, SetupSurfaceId};
    use crate::setup_transaction::plan_artifacts_for_surfaces;
    use crate::skill_sources::{SkillSources, SourceRoot};
    use crate::test_env::{canonical_skill_text, guard, guard::EnvRestore, set_test_user_dirs};

    const GOOD: &str =
        "- Canvas work: `my-canvas`.\n- Saved files: `my-files`; add `my-canvas` for drawings.\n";

    #[cfg(unix)]
    fn set_mode(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("chmod");
    }

    #[cfg(not(unix))]
    fn set_mode(_path: &Path, _mode: u32) {}

    struct Env {
        base: PathBuf,
        home: PathBuf,
        ws: PathBuf,
        // Drop order matters: the environment goes before the lock.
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
            let base = std::env::temp_dir().join(format!("aw-pack-routing-{label}-{nanos}"));
            fs::create_dir_all(base.join("home")).expect("home");
            fs::create_dir_all(base.join("runtime")).expect("runtime");
            set_test_user_dirs(&base.join("home"));
            let ws = base.join("runtime").canonicalize().expect("runtime");
            unsafe {
                std::env::set_var("RIGGVERK_WORKSPACE_PATH", &ws);
                std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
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
                _isolated: isolated,
                _restore: restore,
                _guard: guard,
            }
        }

        fn pack_dir(&self, pack: &str) -> PathBuf {
            self.ws.join("packs").join(pack)
        }

        /// A pack the way a user clones one: owner-writable only, with `skills` as its skills.
        fn pack(&self, pack: &str, skills: &[&str]) -> PathBuf {
            let dir = self.pack_dir(pack);
            for skill in skills {
                let skill_dir = dir.join("skills").join(skill);
                fs::create_dir_all(&skill_dir).expect("skill dir");
                fs::write(skill_dir.join("SKILL.md"), canonical_skill_text(skill, "x"))
                    .expect("SKILL.md");
                set_mode(&skill_dir, 0o755);
                set_mode(&skill_dir.join("SKILL.md"), 0o644);
            }
            fs::create_dir_all(dir.join("skills")).expect("skills");
            for folder in [self.ws.join("packs"), dir.clone(), dir.join("skills")] {
                set_mode(&folder, 0o755);
            }
            dir
        }

        fn routing(&self, pack: &str, text: &str) {
            let path = self.pack_dir(pack).join("routing.md");
            fs::write(&path, text).expect("routing.md");
            set_mode(&path, 0o644);
        }

        fn sources(&self) -> SkillSources {
            SkillSources::for_workspace(&self.ws).expect("sources")
        }

        fn routing_of(&self, pack: &str) -> PackRouting {
            self.sources()
                .packs()
                .iter()
                .find(|report| report.name == pack)
                .map(|report| report.routing.clone())
                .expect("pack listed")
        }

        fn claude_file(&self) -> PathBuf {
            self.home.join(".claude/CLAUDE.md")
        }

        fn read_claude(&self) -> String {
            fs::read_to_string(self.claude_file()).expect("CLAUDE.md")
        }

        fn plan(&self, surface: SetupSurfaceId) -> crate::setup_transaction::PlannedArtifact {
            plan_artifacts_for_surfaces(&[surface], &self.ws, &self.home)
                .expect("plan")
                .into_iter()
                .next()
                .expect("planned artifact")
        }

        fn apply(&self, surfaces: &[&str]) -> SetupResult {
            let surfaces: Vec<String> = surfaces.iter().map(|s| s.to_string()).collect();
            let plan = preview_setup(surfaces.clone()).expect("preview");
            let result = apply_setup(surfaces, true, plan.plan_fingerprint, plan.preview_token)
                .expect("apply");
            assert!(result.success, "apply: {}", result.message);
            result
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn bundle() -> PathBuf {
        crate::setup_roots::bundled_root().expect("bundled root")
    }

    /// Every rules artifact Install writes: the three full harnesses and the light tier's.
    fn rules_artifacts() -> Vec<ArtifactId> {
        let mut artifacts = vec![
            ArtifactId::ClaudeRules,
            ArtifactId::CodexRules,
            ArtifactId::OpenCodeRules,
        ];
        for harness in [
            HarnessId::Copilot,
            HarnessId::Pi,
            HarnessId::Kilo,
            HarnessId::Antigravity,
        ] {
            artifacts.push(ArtifactId::HarnessRules(
                LightHarnessId::new(harness).expect("light harness"),
            ));
        }
        artifacts
    }

    fn bundled_text(artifact: &ArtifactId) -> String {
        let source = artifact.resolve_bundle_source(&bundle()).expect("source");
        fs::read_to_string(source).expect("bundled rules")
    }

    fn expected_section() -> String {
        format!(
            "{SECTION_HEADING}\nRouting from the skill packs in your data folder. Each line names only skills of its own pack.\n### mine pack\n{GOOD}"
        )
    }

    // ── No packs: nothing changes ──

    #[test]
    fn without_routing_and_nothing_disabled_every_rules_source_is_the_bundled_base_byte_for_byte() {
        let env = Env::new("none");
        let check = |label: &str| {
            let sources = env.sources();
            assert_eq!(sources.pack_routing(), "", "{label}");
            for artifact in rules_artifacts() {
                assert_eq!(
                    rules_source_text(&artifact, &sources).expect("source"),
                    bundled_text(&artifact),
                    "{label}: {artifact:?}"
                );
                assert_eq!(
                    crate::setup_fingerprint::artifact_source_digest(
                        &artifact, &sources, &env.home
                    )
                    .expect("digest"),
                    body_digest(&bundled_text(&artifact)),
                    "{label}: {artifact:?}"
                );
            }
        };
        check("no packs folder");
        env.pack("mine", &["my-canvas"]);
        check("a pack without routing.md");
        env.routing("mine", "\n  \n");
        check("a blank routing.md");
        crate::disabled_skills::set(&env.ws, &["my-canvas".to_string()], false).expect("disable");
        check("a disabled skill no line names");
        crate::disabled_skills::set(&env.ws, &["my-canvas".to_string()], true).expect("enable");
        assert!(crate::workspace_layout::state_file(&env.ws, "disabled-skills.json").is_file());
        check("an empty disabled list");

        // And an install writes exactly the bundled block, then has nothing to do.
        env.apply(&["claude_rules"]);
        assert_eq!(
            env.read_claude(),
            render_new(&bundled_text(&ArtifactId::ClaudeRules))
        );
        assert_eq!(
            env.plan(SetupSurfaceId::ClaudeRules).kind,
            OperationKind::NoChange
        );
    }

    // ── Valid routing ──

    #[test]
    fn a_valid_routing_file_is_rendered_into_every_rules_target_and_installed() {
        let env = Env::new("valid");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", GOOD);
        assert_eq!(
            env.routing_of("mine"),
            PackRouting::Applied(GOOD.lines().map(str::to_string).collect())
        );

        let sources = env.sources();
        for artifact in rules_artifacts() {
            let base = bundled_text(&artifact);
            let text = rules_source_text(&artifact, &sources).expect("source");
            assert_eq!(
                text,
                crate::pack_routing::splice(&base, &expected_section()),
                "{artifact:?}"
            );
            // Right after the base's own routing section.
            let routing = text.find("## Skill routing").expect("base routing");
            let pack = text.find(SECTION_HEADING).expect("pack routing");
            let next = text[routing + 1..].find("\n## ").map(|i| i + routing + 2);
            assert_eq!(next, Some(pack), "{artifact:?}");
        }

        let expected = rules_source_text(&ArtifactId::ClaudeRules, &sources).expect("source");
        let planned = env.plan(SetupSurfaceId::ClaudeRules);
        assert_eq!(planned.kind, OperationKind::Create);
        env.apply(&["skills", "claude_rules"]);
        assert_eq!(env.read_claude(), render_new(&expected));
        assert!(env.read_claude().contains("- Canvas work: `my-canvas`."));
        assert_eq!(
            env.plan(SetupSurfaceId::ClaudeRules).kind,
            OperationKind::NoChange
        );
        // Health compares with the same source.
        assert!(crate::pack_routing::health_rules_synced(
            &ArtifactId::ClaudeRules,
            &env.claude_file(),
            &bundle(),
            Some(&env.ws),
        ));

        // The Packs view lists what the pack contributes.
        let library = list_pack_skills().expect("packs");
        let pack = library
            .packs
            .iter()
            .find(|p| p.name == "mine")
            .expect("pack");
        assert_eq!(pack.routing.len(), 2);
        assert_eq!(pack.routing_problem, None);

        // The Library's base template and the Cursor User Rules the user copies carry it too.
        let template = crate::commands::read_agent_template().expect("template");
        assert!(template.content.contains(&expected_section()));
        let cursor = crate::commands::read_doc("templates/cursor/user-rules.md".into())
            .expect("cursor user rules");
        let cursor_base = fs::read_to_string(bundle().join("templates/cursor/user-rules.md"))
            .expect("bundled cursor rules");
        assert_eq!(
            cursor.content,
            crate::pack_routing::splice(&cursor_base, &expected_section())
        );
        assert_ne!(cursor.content, cursor_base);
    }

    // ── Disabled skills ──

    /// The lines of `text` inside its `## Skill routing` section.
    fn base_routing_lines(text: &str) -> Vec<&str> {
        text.lines()
            .skip_while(|line| *line != "## Skill routing")
            .skip(1)
            .take_while(|line| !line.starts_with("## "))
            .collect()
    }

    /// `text` without the bullets of its `## Skill routing` section that name one of `names`.
    fn without_bullets_naming(text: &str, names: &[&str]) -> String {
        let mut out = String::new();
        let mut in_section = false;
        for line in text.split_inclusive('\n') {
            let content = line.trim_end();
            if content.starts_with("## ") {
                in_section = content == "## Skill routing";
            } else if in_section
                && content.starts_with("- ")
                && names
                    .iter()
                    .any(|name| content.contains(&format!("`{name}`")))
            {
                continue;
            }
            out.push_str(line);
        }
        out
    }

    /// A bundled skill a bullet of the base's routing section names, read from the text rather than
    /// assumed, so the test holds whatever the routing says.
    fn routed_bundled_skill(env: &Env) -> String {
        routed_bundled_skills(env)
            .into_iter()
            .next()
            .expect("the base routes to a bundled skill")
    }

    /// Every bundled skill a bullet of the base's routing section names, in the order of the bullets.
    fn routed_bundled_skills(env: &Env) -> Vec<String> {
        let catalog = env.sources().catalog().expect("catalog");
        let base = bundled_text(&ArtifactId::ClaudeRules);
        let mut names: Vec<String> = Vec::new();
        for line in base_routing_lines(&base) {
            if !line.starts_with("- ") {
                continue;
            }
            for entry in &catalog {
                let name = &entry.skill.name;
                if line.contains(&format!("`{name}`")) && !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        names
    }

    fn disable(env: &Env, names: &[&str]) {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        crate::disabled_skills::set(&env.ws, &names, false).expect("disable");
    }

    fn only_canvas_section() -> String {
        format!(
            "{SECTION_HEADING}\nRouting from the skill packs in your data folder. Each line names only skills of its own pack.\n### mine pack\n- Canvas work: `my-canvas`.\n"
        )
    }

    #[test]
    fn permission_and_push_rules_survive_disabled_workflows() {
        let env = Env::new("permanent-guards");
        disable(&env, &["delegate", "pr-workflow", "browser-qa"]);
        let sources = env.sources();
        let mut texts: Vec<_> = rules_artifacts()
            .into_iter()
            .map(|artifact| rules_source_text(&artifact, &sources).unwrap())
            .collect();
        texts.push(
            crate::commands::read_doc("templates/cursor/user-rules.md".into())
                .unwrap()
                .content,
        );
        for text in texts {
            assert!(text.contains("Delegate only when the user requests it."));
            assert!(text.contains("Run the repository gate before pushing."));
            assert!(!text.contains("`pr-workflow`"));
            assert!(!text.contains("`browser-qa`"));
        }
    }

    #[test]
    fn a_disabled_skill_leaves_no_routing_line_in_any_rules_target_or_cursor_user_rules() {
        let env = Env::new("disabled-base");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", GOOD);
        let skill = routed_bundled_skill(&env);
        disable(&env, &[&skill, "my-files"]);

        let sources = env.sources();
        for artifact in rules_artifacts() {
            let base = bundled_text(&artifact);
            let text = rules_source_text(&artifact, &sources).expect("source");
            assert_eq!(
                text,
                crate::pack_routing::splice(
                    &without_bullets_naming(&base, &[&skill]),
                    &only_canvas_section()
                ),
                "{artifact:?}"
            );
            for line in base_routing_lines(&text) {
                assert!(
                    !line.contains(&format!("`{skill}`")),
                    "{artifact:?}: {line}"
                );
            }
            assert!(!text.contains("`my-files`"), "{artifact:?}");
        }

        // What the Library shows, and the Cursor User Rules the user copies by hand, leave it out too.
        let cursor = crate::commands::read_doc("templates/cursor/user-rules.md".into())
            .expect("cursor user rules");
        let cursor_base = fs::read_to_string(bundle().join("templates/cursor/user-rules.md"))
            .expect("bundled cursor rules");
        assert_ne!(
            without_bullets_naming(&cursor_base, &[&skill]),
            cursor_base,
            "the cursor rules route to it"
        );
        assert_eq!(
            cursor.content,
            crate::pack_routing::splice(
                &without_bullets_naming(&cursor_base, &[&skill]),
                &only_canvas_section()
            )
        );
        let template = crate::commands::read_agent_template().expect("template");
        for line in base_routing_lines(&template.content) {
            assert!(!line.contains(&format!("`{skill}`")), "{line}");
        }
        assert!(template.content.contains(&only_canvas_section()));

        // Installed as composed, and health compares with the same text.
        env.apply(&["claude_rules"]);
        let expected = rules_source_text(&ArtifactId::ClaudeRules, &sources).expect("source");
        assert_eq!(env.read_claude(), render_new(&expected));
        assert_eq!(
            env.plan(SetupSurfaceId::ClaudeRules).kind,
            OperationKind::NoChange
        );
        assert!(crate::pack_routing::health_rules_synced(
            &ArtifactId::ClaudeRules,
            &env.claude_file(),
            &bundle(),
            Some(&env.ws),
        ));
    }

    /// A harness's bundled rules may leave base routing bullets out (Claude Code's do). Disabling a
    /// skill whose bullet that harness never had changes nothing there, and still removes the
    /// bullet where the base has it.
    #[test]
    fn disabling_a_skill_a_harness_never_routed_to_leaves_that_harness_unchanged() {
        let env = Env::new("disabled-omitted");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", GOOD);
        let claude_base = bundled_text(&ArtifactId::ClaudeRules);
        let codex_base = bundled_text(&ArtifactId::CodexRules);
        assert!(
            !base_routing_lines(&claude_base)
                .iter()
                .any(|line| line.contains("`handoff`")),
            "Claude's rules leave the handoff bullet out"
        );
        assert!(
            base_routing_lines(&codex_base)
                .iter()
                .any(|line| line.contains("`handoff`")),
            "the shared base routes to handoff"
        );
        disable(&env, &["handoff"]);

        let sources = env.sources();
        assert_eq!(
            rules_source_text(&ArtifactId::ClaudeRules, &sources).expect("claude"),
            crate::pack_routing::splice(&claude_base, &expected_section()),
        );
        assert_eq!(
            rules_source_text(&ArtifactId::CodexRules, &sources).expect("codex"),
            crate::pack_routing::splice(
                &without_bullets_naming(&codex_base, &["handoff"]),
                &expected_section()
            ),
        );
    }

    #[test]
    fn the_library_rules_views_fail_closed_on_an_unusable_disabled_skills_file() {
        let env = Env::new("disabled-unusable-views");
        let path = crate::workspace_layout::state_file(&env.ws, "disabled-skills.json");
        fs::create_dir_all(path.parent().expect("state dir")).expect("state dir");
        fs::write(&path, "not json").expect("garbage");
        let phrase = crate::disabled_skills::UNUSABLE.to_string();
        assert_eq!(
            crate::commands::read_doc("templates/cursor/user-rules.md".into()).map(|_| ()),
            Err(phrase.clone())
        );
        assert_eq!(
            crate::commands::read_agent_template().map(|_| ()),
            Err(phrase)
        );
        // Another bundled doc is not a rules text and reads as usual.
        assert!(crate::commands::read_doc("docs/USING_THE_APP.md".into()).is_ok());

        fs::remove_file(&path).expect("remove");
        assert!(crate::commands::read_agent_template().is_ok());
    }

    #[test]
    fn a_pack_line_naming_a_disabled_skill_is_left_out_and_the_rest_of_the_file_stays() {
        let env = Env::new("disabled-pack");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", GOOD);
        disable(&env, &["my-files"]);

        // Validation still counts the disabled skill as the pack's own: the file is valid.
        assert_eq!(
            env.routing_of("mine"),
            PackRouting::Applied(GOOD.lines().map(str::to_string).collect())
        );
        let sources = env.sources();
        assert_eq!(sources.pack_routing(), only_canvas_section());
        assert_eq!(
            rules_source_text(&ArtifactId::ClaudeRules, &sources).expect("source"),
            crate::pack_routing::splice(
                &bundled_text(&ArtifactId::ClaudeRules),
                &only_canvas_section()
            )
        );
        let library = list_pack_skills().expect("packs");
        let pack = library
            .packs
            .iter()
            .find(|p| p.name == "mine")
            .expect("pack");
        assert_eq!(
            pack.routing,
            vec!["- Canvas work: `my-canvas`.".to_string()]
        );
        assert_eq!(pack.routing_left_out, 1);
        assert_eq!(pack.routing_problem, None);

        // Every line left out: no pack section at all, the base byte for byte.
        disable(&env, &["my-canvas"]);
        let sources = env.sources();
        assert_eq!(sources.pack_routing(), "");
        for artifact in rules_artifacts() {
            assert_eq!(
                rules_source_text(&artifact, &sources).expect("source"),
                bundled_text(&artifact),
                "{artifact:?}"
            );
        }
        let library = list_pack_skills().expect("packs");
        assert_eq!(library.packs[0].routing_left_out, 2);
        assert!(library.packs[0].routing.is_empty());
    }

    #[test]
    fn disabling_is_a_rules_update_with_a_diff_and_undo() {
        let env = Env::new("disabled-update");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", GOOD);
        env.apply(&["skills", "claude_rules"]);
        let before = env.read_claude();

        disable(&env, &["my-files"]);
        let planned = env.plan(SetupSurfaceId::ClaudeRules);
        assert_eq!(planned.kind, OperationKind::Update);
        assert_eq!(planned.rules.expect("rules").plan, RulesPlan::UpdateBlock);
        let diff = preview_rules_diff("claude_rules".into(), None).expect("diff");
        assert!(diff.applicable);
        assert_eq!((diff.added, diff.removed), (0, 1), "{}", diff.diff);
        assert!(
            diff.diff
                .contains("-- Saved files: `my-files`; add `my-canvas` for drawings."),
            "{}",
            diff.diff
        );

        let result = env.apply(&["claude_rules"]);
        let updated = env.read_claude();
        assert!(!updated.contains("`my-files`"));
        assert!(updated.contains("- Canvas work: `my-canvas`."));

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(env.read_claude(), before, "undo restores the block");
        assert!(
            crate::disabled_skills::load(&env.ws)
                .expect("disabled")
                .contains("my-files"),
            "undo does not enable the skill"
        );
        assert_eq!(
            env.plan(SetupSurfaceId::ClaudeRules).kind,
            OperationKind::Update
        );
    }

    // ── Invalid routing ──

    #[test]
    fn one_invalid_line_excludes_the_whole_file_with_a_finding() {
        let env = Env::new("invalid");
        env.pack("mine", &["my-canvas"]);
        env.pack("other", &["their-skill"]);
        let cases = [
            (
                "- Canvas: `my-canvas`.\n- Bugs: `diagnose`.\n",
                "line 2 names a skill",
            ),
            (
                "- Canvas: `my-canvas` and `their-skill`.\n",
                "line 1 names a skill",
            ),
            (
                "- Canvas: `my-canvas`.\n<!-- END RIGGVERK BASE -->\n",
                "line 2 is not a",
            ),
            (
                "- Canvas: `my-canvas`.\n- <!-- x --> `my-canvas`\n",
                "line 2 holds markup",
            ),
            ("- Canvas: `my-canvas`.\n## Mine\n", "line 2 is not a"),
            (
                "- Canvas: `my-canvas`.\n- ``` `my-canvas`\n",
                "line 2 holds a code fence",
            ),
            (
                "- Canvas: `my-canvas`.\n- just text\n",
                "line 2 names no skill",
            ),
        ];
        for (text, phrase) in cases {
            env.routing("mine", text);
            let routing = env.routing_of("mine");
            let problem = routing
                .problem()
                .unwrap_or_else(|| panic!("{text:?}: {routing:?}"));
            assert!(problem.starts_with("routing.md is not used: "), "{problem}");
            assert!(problem.contains(phrase), "{text:?}: {problem}");
            assert!(!problem.contains("Canvas"), "no file text: {problem}");
            let sources = env.sources();
            assert_eq!(sources.pack_routing(), "", "{text:?}: nothing is applied");
            assert_eq!(
                rules_source_text(&ArtifactId::ClaudeRules, &sources).expect("source"),
                bundled_text(&ArtifactId::ClaudeRules)
            );
            let library = list_pack_skills().expect("packs");
            let pack = library
                .packs
                .iter()
                .find(|p| p.name == "mine")
                .expect("pack");
            assert!(pack.routing.is_empty());
            assert_eq!(pack.routing_problem.as_deref(), Some(problem));
        }
    }

    #[test]
    fn a_line_for_a_shadowed_skill_is_left_out_and_the_rest_stays() {
        let env = Env::new("shadowed");
        // `diagnose` is a bundled skill: the pack's copy is shadowed, so its line is left out,
        // and the file stays valid for the pack's other lines.
        env.pack("mine", &["my-canvas", "diagnose"]);
        env.routing("mine", "- Bugs: `diagnose`.\n- Canvas: `my-canvas`.\n");
        assert!(env.routing_of("mine").problem().is_none());
        let library = list_pack_skills().expect("packs");
        let pack = library
            .packs
            .iter()
            .find(|p| p.name == "mine")
            .expect("pack");
        assert_eq!(pack.routing, vec!["- Canvas: `my-canvas`.".to_string()]);
        assert_eq!(pack.routing_left_out, 1);
        assert!(!env.sources().pack_routing().contains("diagnose"));
        assert!(env.sources().pack_routing().contains("my-canvas"));
    }

    // ── Held and forgotten packs ──

    #[test]
    fn a_held_or_forgotten_pack_contributes_nothing() {
        let env = Env::new("held");
        env.pack("mine", &["my-canvas"]);
        env.routing("mine", "- Canvas: `my-canvas`.\n");
        env.apply(&["skills", "claude_rules"]);
        assert!(env.read_claude().contains(SECTION_HEADING));

        // The pack turns unreadable: its installed skill is held, and its routing is not read.
        set_mode(&env.pack_dir("mine"), 0o777);
        if cfg!(unix) {
            let sources = env.sources();
            assert_eq!(
                sources.held_names().into_iter().collect::<Vec<_>>(),
                ["my-canvas"]
            );
            assert_eq!(sources.packs()[0].routing, PackRouting::None);
            assert_eq!(sources.pack_routing(), "");
            // The block goes back to the bundled base, as an ordinary update.
            let planned = env.plan(SetupSurfaceId::ClaudeRules);
            assert_eq!(planned.kind, OperationKind::Update);
        }
        set_mode(&env.pack_dir("mine"), 0o755);

        // The folder goes away and the pack is forgotten: nothing routes either.
        fs::remove_dir_all(env.pack_dir("mine")).expect("remove pack");
        crate::skill_sources::forget_pack(&env.ws, "mine").expect("forget");
        assert_eq!(env.sources().pack_routing(), "");
        env.apply(&["skills", "claude_rules"]);
        assert_eq!(
            env.read_claude(),
            render_new(&bundled_text(&ArtifactId::ClaudeRules))
        );
    }

    // ── Changes, diff and undo ──

    #[test]
    fn editing_routing_is_an_update_with_a_diff_and_undo_restores_the_block() {
        let env = Env::new("update");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", "- Canvas: `my-canvas`.\n");
        env.apply(&["skills", "claude_rules"]);
        let before = env.read_claude();
        // The user's own refinements below END stay through both directions.
        let refined = format!("{before}\n## Mine\n- keep this\n");
        fs::write(env.claude_file(), &refined).expect("refine");

        env.routing("mine", "- Canvas: `my-canvas`.\n- Files: `my-files`.\n");
        let planned = env.plan(SetupSurfaceId::ClaudeRules);
        assert_eq!(planned.kind, OperationKind::Update);
        assert_eq!(planned.rules.expect("rules").plan, RulesPlan::UpdateBlock);

        let diff = preview_rules_diff("claude_rules".into(), None).expect("diff");
        assert!(diff.applicable);
        assert_eq!((diff.added, diff.removed), (1, 0), "{}", diff.diff);
        assert!(diff.diff.contains("+- Files: `my-files`."), "{}", diff.diff);

        let preview = preview_setup(vec!["claude_rules".into()]).expect("preview");
        assert!(preview.has_pending_changes);
        let result = env.apply(&["claude_rules"]);
        let updated = env.read_claude();
        assert!(updated.contains("- Files: `my-files`."));
        assert!(updated.ends_with("\n## Mine\n- keep this\n"));

        let rolled = rollback_setup_transaction(result.transaction_id, false).expect("rollback");
        assert!(rolled.success, "{}", rolled.message);
        assert_eq!(
            env.read_claude(),
            refined,
            "undo restores the previous block"
        );
    }

    // ── Unsafe files ──

    #[cfg(unix)]
    #[test]
    fn a_symlinked_oversized_or_shared_routing_file_is_refused() {
        let env = Env::new("unsafe");
        env.pack("mine", &["my-canvas"]);
        let path = env.pack_dir("mine").join("routing.md");

        let target = env.base.join("elsewhere.md");
        fs::write(&target, "- Canvas: `my-canvas`.\n").expect("target");
        std::os::unix::fs::symlink(&target, &path).expect("symlink");
        let routing = env.routing_of("mine");
        assert!(
            routing.problem().is_some_and(|p| p.contains("symlink")),
            "{routing:?}"
        );
        assert_eq!(env.sources().pack_routing(), "");
        fs::remove_file(&path).expect("unlink");

        let line = "- Canvas: `my-canvas`.\n";
        env.routing("mine", &line.repeat(12288 / line.len() + 1));
        let routing = env.routing_of("mine");
        assert!(
            routing
                .problem()
                .is_some_and(|p| p.contains("larger than 12288 bytes")),
            "{routing:?}"
        );
        assert_eq!(env.sources().pack_routing(), "");

        env.routing("mine", line);
        assert!(env.routing_of("mine").problem().is_none());
        set_mode(&path, 0o666);
        let routing = env.routing_of("mine");
        assert!(
            routing.problem().is_some_and(|p| p.contains("writable")),
            "{routing:?}"
        );
        assert_eq!(env.sources().pack_routing(), "");

        set_mode(&path, 0o644);
        fs::remove_file(&path).expect("remove");
        fs::create_dir(&path).expect("a folder named routing.md");
        let routing = env.routing_of("mine");
        assert!(
            routing
                .problem()
                .is_some_and(|p| p.contains("not a regular file")),
            "{routing:?}"
        );
    }

    #[test]
    fn a_conversion_leaves_out_pack_routing_to_a_disabled_skill() {
        let env = Env::new("convert-disabled-routing");
        env.pack("mine", &["my-canvas", "my-files"]);
        env.routing("mine", GOOD);
        env.apply(&["skills", "claude_rules"]);

        let before = env.read_claude();
        let edited = before.replacen("Cite code as file:line.", "Cite code as path:line.", 1);
        assert_ne!(before, edited);
        fs::write(env.claude_file(), edited).expect("edit");
        disable(&env, &["my-files"]);

        let preview = crate::commands::preview_rules_conversion("claude_rules".into())
            .expect("conversion preview");
        assert!(preview.applicable, "{:?}", preview.reason);
        assert_eq!(preview.moved_sections, vec!["## Evidence"]);
        let (block, moved) = preview
            .result
            .split_once(crate::rules_block::END_MARKER)
            .expect("END marker");
        assert!(moved.contains("Cite code as path:line."), "{moved}");
        assert!(!moved.contains(SECTION_HEADING), "{moved}");
        assert!(!preview.result.contains("`my-files`"), "{}", preview.result);
        assert!(
            block.contains("- Canvas work: `my-canvas`."),
            "the block gets the routing composed now"
        );
    }

    /// Disable `first`, install, edit the `## Evidence` section by hand (and append `own` to the
    /// `## Skill routing` section when given), change the disabled list to `now`, and preview the
    /// conversion of CLAUDE.md: its moved sections and the file it would write.
    fn convert_after_a_changed_disabled_list(
        label: &str,
        first: &str,
        now: &[&str],
        own: Option<&str>,
    ) -> (Vec<String>, String) {
        let env = Env::new(label);
        disable(&env, &[first]);
        env.apply(&["claude_rules"]);
        let before = env.read_claude();
        let mut edited = before.replacen("Cite code as file:line.", "Cite code as path:line.", 1);
        if let Some(own) = own {
            edited = edited.replacen("\n\n## Task flow", &format!("\n{own}\n\n## Task flow"), 1);
        }
        assert_ne!(before, edited);
        fs::write(env.claude_file(), edited).expect("edit");
        crate::disabled_skills::set(&env.ws, &[first.to_string()], true).expect("enable");
        disable(&env, now);
        let preview = crate::commands::preview_rules_conversion("claude_rules".into())
            .expect("conversion preview");
        assert!(preview.applicable, "{label}: {:?}", preview.reason);
        (preview.moved_sections, preview.result)
    }

    #[test]
    fn a_conversion_leaves_out_base_routing_written_for_another_disabled_list() {
        let skills = {
            let env = Env::new("convert-routing-names");
            routed_bundled_skills(&env)
        };
        let [first, second, ..] = skills.as_slice() else {
            panic!("the base routes to two bundled skills: {skills:?}");
        };
        let named = |text: &str, name: &str| text.contains(&format!("`{name}`"));
        // The same list as at the install, a second skill disabled since, and the first enabled again.
        for (label, now) in [
            ("convert-routing-same", vec![first.as_str()]),
            (
                "convert-routing-more",
                vec![first.as_str(), second.as_str()],
            ),
            ("convert-routing-none", vec![]),
        ] {
            let (moved_sections, result) =
                convert_after_a_changed_disabled_list(label, first, &now, None);
            assert_eq!(moved_sections, vec!["## Evidence"], "{label}");
            let (block, moved) = result
                .split_once(crate::rules_block::END_MARKER)
                .expect("END marker");
            assert!(
                moved.contains("Cite code as path:line."),
                "{label}: {moved}"
            );
            for name in [first, second] {
                let disabled = now.contains(&name.as_str());
                assert_eq!(named(&result, name), !disabled, "{label}: {name}");
                assert_eq!(named(block, name), !disabled, "{label}: {name}");
            }
        }

        // A bullet the user added to the section is theirs: the section moves like any other.
        let own = "- My own review step: `diagnose` first.";
        let (moved_sections, result) = convert_after_a_changed_disabled_list(
            "convert-routing-own",
            first,
            &[first.as_str()],
            Some(own),
        );
        assert_eq!(moved_sections, vec!["## Skill routing", "## Evidence"]);
        let moved = result
            .split_once(crate::rules_block::END_MARKER)
            .expect("END marker")
            .1;
        assert!(moved.contains(own), "{moved}");
    }
}
