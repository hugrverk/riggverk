//! Contract for the user's own rules in every agent (`own-rules.json`): the own text of one agent's
//! rules file becomes the last section of the managed block of every other rules file, through the
//! reviewed Update, with undo, health, the Cursor User Rules and uninstall.
//!
//! Drives the real preview, apply, rollback and uninstall commands against a temp HOME and data
//! folder; never touches the real profile.

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::MutexGuard;

    use crate::agent_targets::HarnessId;
    use crate::artifact_registry::ArtifactId;
    use crate::commands::setup::{
        apply_setup, apply_uninstall, preview_setup, preview_uninstall, rollback_setup_transaction,
        SetupResult,
    };
    use crate::commands::{get_own_rules, set_own_rules};
    use crate::own_rules::{SECTION_HEADING, UNUSABLE};
    use crate::pack_routing::{health_rules_synced, rules_source_text};
    use crate::rules_block::render_new;
    use crate::setup_lifecycle::{OperationKind, SetupSurfaceId};
    use crate::setup_transaction::plan_artifacts_for_surfaces;
    use crate::skill_sources::{SkillSources, SourceRoot};
    use crate::test_env::{guard, guard::EnvRestore, set_test_user_dirs};

    const MINE: &str = "# My rules\n\n- Prefer tabs.\n- Answer in Swedish.\n";
    /// The rules files other than the source's. Claude Code's `CLAUDE.md` holds only the user's text
    /// (no block yet), which Install offers to convert rather than writes over.
    const RULES: [&str; 2] = ["codex_rules", "open_code_rules"];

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
                "XDG_CONFIG_HOME",
            ] {
                unsafe { std::env::remove_var(key) };
            }
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let base = std::env::temp_dir().join(format!("aw-own-rules-{label}-{nanos}"));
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

        fn choice_file(&self) -> PathBuf {
            crate::workspace_layout::state_file(&self.ws, crate::own_rules::OWN_RULES_FILE)
        }

        fn sources(&self) -> SkillSources {
            SkillSources::for_workspace(&self.ws).expect("sources")
        }

        fn claude(&self) -> PathBuf {
            self.home.join(".claude/CLAUDE.md")
        }

        fn codex(&self) -> PathBuf {
            self.home.join(".codex/AGENTS.md")
        }

        fn write_claude(&self, text: &str) {
            fs::create_dir_all(self.home.join(".claude")).expect(".claude");
            fs::write(self.claude(), text).expect("CLAUDE.md");
        }

        fn read(&self, path: &Path) -> String {
            fs::read_to_string(path).expect("rules file")
        }

        fn kind(&self, surface: SetupSurfaceId) -> OperationKind {
            plan_artifacts_for_surfaces(&[surface], &self.ws, &self.home)
                .expect("plan")
                .into_iter()
                .next()
                .expect("planned artifact")
                .kind
        }

        fn apply(&self, surfaces: &[&str]) -> SetupResult {
            let surfaces: Vec<String> = surfaces.iter().map(|s| s.to_string()).collect();
            let plan = preview_setup(surfaces.clone()).expect("preview");
            let result = apply_setup(surfaces, true, plan.plan_fingerprint, plan.preview_token)
                .expect("apply");
            assert!(result.success, "apply: {}", result.message);
            result
        }

        fn pending(&self) -> bool {
            preview_setup(RULES.iter().map(|s| s.to_string()).collect())
                .expect("preview")
                .has_pending_changes
        }

        fn codex_synced(&self) -> bool {
            health_rules_synced(
                &ArtifactId::CodexRules,
                &self.codex(),
                &crate::setup_roots::bundled_root().expect("bundle"),
                Some(&self.ws),
            )
        }
    }

    impl Drop for Env {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.base);
        }
    }

    fn cursor_rules() -> Result<String, String> {
        crate::commands::read_doc("templates/cursor/user-rules.md".into()).map(|doc| doc.content)
    }

    /// The text of the block between its markers in `file`.
    fn block_of(file: &str) -> String {
        crate::rules_block::parse(file)
            .expect("parse")
            .expect("block")
            .body
            .to_string()
    }

    #[test]
    fn off_adds_nothing_anywhere() {
        let env = Env::new("off");
        env.write_claude(MINE);
        let sources = env.sources();
        assert!(sources.own_rules().expect("own rules").is_none());
        let codex = rules_source_text(&ArtifactId::CodexRules, &sources).expect("codex");
        assert!(!codex.contains(SECTION_HEADING));
        assert!(!cursor_rules().expect("cursor").contains(SECTION_HEADING));
        let choice = get_own_rules().expect("get");
        assert_eq!((choice.source, choice.problem), (None, None));
        // Off with no file writes nothing.
        set_own_rules(None).expect("off");
        assert!(!env.choice_file().exists());
    }

    #[test]
    fn claudes_own_rules_reach_every_other_rules_file_and_never_claudes_own() {
        let env = Env::new("claude");
        env.write_claude(MINE);
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        let choice = get_own_rules().expect("get");
        assert_eq!(choice.source, Some(HarnessId::Claude));
        assert_eq!(choice.from.as_deref(), Some("~/.claude/CLAUDE.md"));
        assert_eq!(choice.lines, 3);
        assert_eq!(choice.problem, None);

        env.apply(&RULES);
        let codex = block_of(&env.read(&env.codex()));
        assert!(codex.contains(SECTION_HEADING), "{codex}");
        assert!(codex.ends_with(MINE), "{codex}");
        let opencode = block_of(&env.read(&env.home.join(".config/opencode/AGENTS.md")));
        assert!(opencode.ends_with(MINE));
        assert_eq!(env.read(&env.claude()), MINE, "the source is left as it is");
        let claude = rules_source_text(&ArtifactId::ClaudeRules, &env.sources()).expect("claude");
        assert!(
            !claude.contains(SECTION_HEADING),
            "the source never gets the section"
        );
        assert!(!env.pending());
        assert!(env.codex_synced());
        let cursor = cursor_rules().expect("cursor");
        assert!(cursor.ends_with(MINE), "{cursor}");
    }

    #[test]
    fn an_edit_of_the_source_is_an_update_and_a_stale_preview_is_refused() {
        let env = Env::new("edit");
        env.write_claude(MINE);
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        env.apply(&RULES);
        let edited = format!("{}\n- Keep diffs small.\n", env.read(&env.claude()));
        fs::write(env.claude(), &edited).expect("edit");
        assert_eq!(env.kind(SetupSurfaceId::CodexRules), OperationKind::Update);
        assert!(!env.codex_synced());

        let preview = preview_setup(vec!["codex_rules".into()]).expect("preview");
        fs::write(env.claude(), format!("{edited}- One more.\n")).expect("edit again");
        let stale = apply_setup(
            vec!["codex_rules".into()],
            true,
            preview.plan_fingerprint,
            preview.preview_token,
        );
        assert!(
            stale.as_ref().is_err() || stale.as_ref().is_ok_and(|result| !result.success),
            "{stale:?}"
        );
        // OpenCode's file waits for the same change.
        assert!(env.pending());
        env.apply(&RULES);
        assert!(block_of(&env.read(&env.codex())).contains("- One more."));
        assert!(!env.pending());
    }

    #[test]
    fn off_again_takes_the_section_out_and_undo_puts_it_back() {
        let env = Env::new("undo");
        env.write_claude(MINE);
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        env.apply(&RULES);
        let with = env.read(&env.codex());
        set_own_rules(None).expect("off");
        assert!(env.choice_file().is_file());
        let result = env.apply(&["codex_rules"]);
        let without = env.read(&env.codex());
        assert!(!without.contains(SECTION_HEADING));
        assert_eq!(
            without,
            render_new(
                &rules_source_text(&ArtifactId::CodexRules, &env.sources()).expect("source")
            )
        );
        let undone = rollback_setup_transaction(result.transaction_id, false).expect("undo");
        assert!(undone.success, "undo: {}", undone.message);
        assert_eq!(env.read(&env.codex()), with);
    }

    #[test]
    fn a_hand_edit_inside_the_section_is_a_conflict() {
        let env = Env::new("hand-edit");
        env.write_claude(MINE);
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        env.apply(&RULES);
        let codex = env.read(&env.codex());
        fs::write(
            env.codex(),
            codex.replace("- Prefer tabs.", "- Prefer spaces."),
        )
        .expect("hand edit");
        assert_eq!(
            env.kind(SetupSurfaceId::CodexRules),
            OperationKind::Conflict
        );
    }

    #[test]
    fn only_the_text_outside_the_apps_block_of_the_source_counts() {
        let env = Env::new("outside");
        env.apply(&["claude_rules"]);
        let claude = env.read(&env.claude());
        assert!(claude.contains("BEGIN RIGGVERK BASE"));
        fs::write(
            env.claude(),
            format!("Above the block.\n\n{claude}\nBelow the block.\n"),
        )
        .expect("own text");
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        env.apply(&["codex_rules"]);
        // Claude's own file keeps its block as it is: nothing to do there.
        assert_eq!(
            env.kind(SetupSurfaceId::ClaudeRules),
            OperationKind::NoChange
        );
        let codex = block_of(&env.read(&env.codex()));
        assert!(
            codex.ends_with("Above the block.\n\nBelow the block.\n"),
            "{codex}"
        );
        assert!(
            !codex.contains("## Skill routing\n\n## Your"),
            "no base text copied"
        );
    }

    #[test]
    fn a_source_that_cannot_be_used_fails_the_others_closed_but_not_its_own_file_or_uninstall() {
        let env = Env::new("unreadable");
        env.write_claude(MINE);
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        env.apply(&RULES);
        let codex = env.read(&env.codex());

        // An open code fence would hide the block's END in every other file.
        fs::write(
            env.claude(),
            format!("{}\n```\nunclosed\n", env.read(&env.claude())),
        )
        .expect("fence");
        let refused =
            rules_source_text(&ArtifactId::CodexRules, &env.sources()).expect_err("refused");
        assert!(refused.contains("close every code fence"), "{refused}");
        assert_eq!(
            env.kind(SetupSurfaceId::CodexRules),
            OperationKind::Unavailable
        );
        assert_ne!(
            env.kind(SetupSurfaceId::ClaudeRules),
            OperationKind::Unavailable
        );

        // A link is not followed.
        #[cfg(unix)]
        {
            let real = env.home.join("elsewhere.md");
            fs::write(&real, MINE).expect("real");
            fs::remove_file(env.claude()).expect("rm");
            std::os::unix::fs::symlink(&real, env.claude()).expect("link");
            let problem = get_own_rules().expect("get").problem.expect("problem");
            assert!(problem.contains("is a link"), "{problem}");
            assert_eq!(
                env.kind(SetupSurfaceId::CodexRules),
                OperationKind::Unavailable
            );
            fs::remove_file(env.claude()).expect("rm link");
        }
        assert_eq!(env.read(&env.codex()), codex, "nothing is written");

        // Uninstall is not blocked: the section goes with the block it is part of.
        let plan = preview_uninstall().expect("uninstall preview");
        let removed =
            apply_uninstall(plan.plan_fingerprint, plan.preview_token).expect("uninstall");
        assert!(removed.success, "uninstall: {}", removed.message);
        assert!(!env.codex().exists());
        assert!(env.choice_file().is_file(), "uninstall keeps the choice");
    }

    #[test]
    fn a_choice_file_that_cannot_be_used_fails_every_rules_file_closed() {
        let env = Env::new("unusable");
        fs::create_dir_all(env.choice_file().parent().expect("state")).expect("state dir");
        for raw in ["not json", r#"{"schema_version": 1, "source": "cursor"}"#] {
            fs::write(env.choice_file(), raw).expect("garbage");
            let sources = env.sources();
            assert_eq!(sources.own_rules().err(), Some(UNUSABLE));
            assert_eq!(
                rules_source_text(&ArtifactId::ClaudeRules, &sources),
                Err(UNUSABLE.to_string())
            );
            assert_eq!(
                get_own_rules().expect("get").problem.as_deref(),
                Some(UNUSABLE)
            );
            assert_eq!(set_own_rules(None), Err(UNUSABLE.to_string()));
            assert_eq!(fs::read_to_string(env.choice_file()).expect("file"), raw);
        }
    }

    #[test]
    fn a_section_whose_record_and_choice_are_gone_is_a_conflict_never_a_silent_rewrite() {
        let env = Env::new("lost");
        env.write_claude(MINE);
        set_own_rules(Some(HarnessId::Claude)).expect("choose");
        env.apply(&RULES);
        fs::remove_file(env.choice_file()).expect("choice gone");
        fs::remove_file(env.ws.join(crate::managed_state::MANAGED_STATE_REL)).expect("record gone");
        assert_eq!(
            env.kind(SetupSurfaceId::CodexRules),
            OperationKind::Conflict
        );
    }
}
