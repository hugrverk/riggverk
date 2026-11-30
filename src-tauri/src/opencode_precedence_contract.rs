//! End to end: a JSONC `opencode.json` through the review and an install. Temp HOME only.

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::setup_lifecycle::{OperationKind, SetupPlan, SetupSurfaceId};

/// Stands for a secret in the user's file: it must never reach the review.
const SECRET: &str = "sk-test-PRIVATE-456";

fn temp_root(name: &str) -> PathBuf {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock before unix epoch")
        .as_nanos();
    std::env::temp_dir().join(format!("riggverk-precedence-contract-{name}-{nonce}"))
}

fn preview() -> SetupPlan {
    crate::commands::preview_setup(vec!["open_code_config".into()]).expect("preview")
}

fn apply(plan: &SetupPlan) -> Result<crate::commands::setup::SetupResult, String> {
    crate::commands::apply_setup(
        vec!["open_code_config".into()],
        true,
        plan.plan_fingerprint.clone(),
        plan.preview_token.clone(),
    )
}

#[test]
fn a_commented_opencode_json_is_reviewed_with_its_reason_and_never_rewritten() {
    let _guard = crate::test_env::guard::lock();
    let _env = crate::test_env::guard::EnvRestore::capture();
    let base = temp_root("commented");
    fs::create_dir_all(&base).expect("create base");
    crate::test_env::set_test_user_dirs(&base);
    unsafe {
        std::env::set_var("RIGGVERK_WORKSPACE_PATH", base.join("workspace"));
        std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
    }
    let home = crate::agent_targets::home_dir().expect("resolved home");
    let config = home.join(".config/opencode/opencode.json");

    let first = apply(&preview()).expect("first install");
    assert!(first.success, "{}", first.message);
    let strict = fs::read_to_string(&config).expect("installed config");
    let mut installed: serde_json::Value = serde_json::from_str(&strict).expect("strict JSON");

    // OpenCode reads both files below; the app compares them but never writes either.
    let commented = format!("// mine: {SECRET}\n{strict}");
    installed["model"] = serde_json::json!("mine/other");
    let changed = format!(
        "// mine: {SECRET}\n{},\n}}\n",
        serde_json::to_string_pretty(&installed)
            .unwrap()
            .trim_end()
            .strip_suffix('}')
            .unwrap()
    );
    for (text, reason) in [
        (&commented, "opencode.json has comments;"),
        (&changed, "opencode.json has comments and trailing commas;"),
    ] {
        fs::write(&config, text).expect("write JSONC config");
        let plan = preview();
        let operation = plan
            .operations
            .iter()
            .find(|op| op.surface == SetupSurfaceId::OpenCodeConfig)
            .expect("config operation");
        assert_eq!(operation.kind, OperationKind::Conflict, "{operation:?}");
        assert!(
            operation.summary.contains(reason) && operation.summary.contains("opencode.jsonc"),
            "{}",
            operation.summary
        );
        let review = serde_json::to_string(&plan).expect("serialize plan");
        assert!(
            !review.contains(SECRET) && !review.contains("mine:"),
            "{review}"
        );

        let _ = apply(&plan);
        assert_eq!(
            &fs::read_to_string(&config).expect("config after apply"),
            text,
            "the app never rewrites a JSONC opencode.json"
        );
    }

    let _ = fs::remove_dir_all(&base);
}

/// A temp HOME, workspace and backup folder for one test; the guards restore the environment.
struct Isolated {
    base: PathBuf,
    home: PathBuf,
    _env: crate::test_env::guard::EnvRestore,
    _guard: std::sync::MutexGuard<'static, ()>,
}

impl Isolated {
    fn new(name: &str) -> Self {
        let guard = crate::test_env::guard::lock();
        let env = crate::test_env::guard::EnvRestore::capture();
        let base = temp_root(name);
        fs::create_dir_all(&base).expect("create base");
        crate::test_env::set_test_user_dirs(&base);
        unsafe {
            std::env::set_var("RIGGVERK_WORKSPACE_PATH", base.join("workspace"));
            std::env::set_var("RIGGVERK_BACKUP_DIR", base.join("backups"));
            std::env::remove_var("CODEX_HOME");
            std::env::remove_var("PLAYWRIGHT_MCP_CONFIG_PATH");
        }
        let home = crate::agent_targets::home_dir().expect("resolved home");
        Self {
            base,
            home,
            _env: env,
            _guard: guard,
        }
    }

    fn config(&self) -> PathBuf {
        self.home.join(".config/opencode/opencode.json")
    }

    /// The `opencode.json` of a first install: there is no `tui.json` and no Playwright file yet.
    fn write_config(&self, text: &str) {
        fs::create_dir_all(self.config().parent().unwrap()).unwrap();
        fs::write(self.config(), text).unwrap();
    }
}

impl Drop for Isolated {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

const COMMENTED: &str = "// mine: sk-test-PRIVATE-456\n{\"share\": \"manual\"}\n";

fn config_operation(plan: &SetupPlan) -> &crate::setup_lifecycle::PlannedOperation {
    plan.operations
        .iter()
        .find(|op| op.surface == SetupSurfaceId::OpenCodeConfig)
        .expect("config operation")
}

#[test]
fn a_commented_opencode_json_beside_files_to_create_still_previews() {
    let mut failures = Vec::new();
    for (text, surfaces) in [
        (COMMENTED, vec!["open_code_config"]),
        (COMMENTED, vec!["open_code_config", "skills"]),
        (
            "not json at all: sk-test-PRIVATE-456\n",
            vec!["open_code_config"],
        ),
    ] {
        let env = Isolated::new("mixed-preview");
        env.write_config(text);
        let plan = match crate::commands::preview_setup(
            surfaces.iter().map(|s| s.to_string()).collect(),
        ) {
            Ok(plan) => plan,
            Err(error) => {
                failures.push(format!("{surfaces:?}, {} bytes: {error}", text.len()));
                continue;
            }
        };
        assert!(plan.plan_fingerprint.is_some(), "{surfaces:?}");
        let review = serde_json::to_string(&plan).expect("serialize plan");
        assert!(
            !review.contains(SECRET) && !review.contains("mine:"),
            "{review}"
        );
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_install_of_that_preview_writes_the_other_files_and_leaves_the_config() {
    let env = Isolated::new("mixed-apply");
    env.write_config(COMMENTED);
    let plan = preview();
    let result = apply(&plan).expect("apply");
    assert!(result.success, "{}", result.message);

    assert_eq!(fs::read_to_string(env.config()).unwrap(), COMMENTED);
    assert!(env.home.join(".config/opencode/tui.json").is_file());
    let state = crate::managed_state::read_managed_state(&env.base.join("workspace"))
        .expect("managed state");
    let identity = crate::managed_state::artifact_identity(
        &crate::artifact_registry::ArtifactId::OpenCodeConfig,
    );
    assert!(
        state
            .artifacts
            .iter()
            .all(|record| record.identity != identity),
        "no record of opencode.json"
    );
    let manifest: crate::setup_transaction::ArtifactTransactionManifest = serde_json::from_str(
        &fs::read_to_string(
            crate::commands::backups::backup_root()
                .expect("backup root")
                .join("setup")
                .join(&result.transaction_id)
                .join("manifest.json"),
        )
        .expect("manifest"),
    )
    .expect("parse manifest");
    assert_eq!(
        manifest.receipt.expect("receipt").left_for_you,
        vec![crate::setup_transaction::SetupReceiptItem {
            surface: SetupSurfaceId::OpenCodeConfig,
            reason: crate::setup_transaction::SetupReceiptReason::Conflict,
        }]
    );

    // Left alone, the file is the surface's only change, and its reason says why.
    let next = preview();
    let operation = config_operation(&next);
    assert_eq!(operation.kind, OperationKind::Conflict, "{operation:?}");
    assert!(
        operation.summary.contains("opencode.json has comments;"),
        "{}",
        operation.summary
    );
    assert_eq!(next.plan_fingerprint, None);
}

#[test]
fn an_edit_of_the_commented_config_after_the_preview_makes_the_install_stale() {
    let env = Isolated::new("mixed-stale");
    env.write_config(COMMENTED);
    let plan = preview();
    fs::write(env.config(), format!("{COMMENTED}// one more line\n")).unwrap();
    let error = apply(&plan).expect_err("a stale preview");
    assert!(
        error.starts_with("Plan fingerprint mismatch: state changed after preview"),
        "{error}"
    );
    assert!(!env.home.join(".config/opencode/tui.json").exists());
}

#[cfg(unix)]
#[test]
/// A file the planner cannot open at all: the fingerprint takes the marker without a digest of
/// the bytes, the review names the file as left without a reason, and nothing writes it.
fn an_opencode_json_that_cannot_be_read_beside_files_to_create_still_previews() {
    use std::os::unix::fs::PermissionsExt;
    let env = Isolated::new("mixed-unreadable");
    env.write_config(COMMENTED);
    fs::set_permissions(env.config(), fs::Permissions::from_mode(0o000)).unwrap();
    if fs::read(env.config()).is_ok() {
        // A process that reads it anyway (root) cannot show this case.
        fs::set_permissions(env.config(), fs::Permissions::from_mode(0o600)).unwrap();
        return;
    }
    let plan = crate::commands::preview_setup(vec!["open_code_config".into()]);
    fs::set_permissions(env.config(), fs::Permissions::from_mode(0o600)).unwrap();
    let plan = plan.expect("preview");
    assert!(plan.plan_fingerprint.is_some());
    assert_eq!(
        review_lines(&plan).last().map(String::as_str),
        Some(LEFT_WITHOUT_REASON)
    );
    assert_eq!(fs::read_to_string(env.config()).unwrap(), COMMENTED);
}

#[test]
fn the_review_of_that_preview_names_the_config_it_leaves_with_its_reason() {
    let left = "! ~/.config/opencode/opencode.json (opencode.json has comments; the app writes strict JSON only and leaves this file as is: move your own settings and their comments to opencode.jsonc (OpenCode reads it after opencode.json) and keep opencode.json strict JSON)";
    // The other files are new, or `tui.json` is the user's and gets the managed keys.
    for (tui, kind) in [
        (None, OperationKind::Create),
        (Some("{\"theme\": \"dark\"}\n"), OperationKind::Update),
    ] {
        let env = Isolated::new("mixed-review");
        env.write_config(COMMENTED);
        if let Some(tui) = tui {
            fs::write(env.home.join(".config/opencode/tui.json"), tui).unwrap();
        }
        let plan = preview();
        let operation = config_operation(&plan);
        assert_eq!(operation.kind, kind, "{operation:?}");
        assert_eq!(
            operation.details.last().map(String::as_str),
            Some(left),
            "{operation:?}"
        );
        assert!(
            operation.details[..operation.details.len() - 1]
                .iter()
                .any(|line| line.contains("tui.json")),
            "{operation:?}"
        );
    }
}

/// The review line of an `opencode.json` the plan leaves without a reason it can name.
const LEFT_WITHOUT_REASON: &str = "! ~/.config/opencode/opencode.json (opencode.json is left as it is; the app does not edit this file)";

fn review_lines(plan: &SetupPlan) -> Vec<String> {
    config_operation(plan).details.clone()
}

#[test]
fn a_strict_opencode_json_beside_files_to_create_gets_no_left_line() {
    let env = Isolated::new("mixed-strict");
    env.write_config("{\"share\": \"manual\"}\n");
    let lines = review_lines(&preview());
    assert!(!lines.is_empty(), "the surface writes its other files");
    assert!(lines.iter().all(|line| !line.starts_with('!')), "{lines:?}");
}

#[test]
fn an_opencode_json_over_the_size_bound_beside_files_to_create_is_named_as_left() {
    let env = Isolated::new("mixed-oversize");
    let padding = "x".repeat(1024 * 1024);
    env.write_config(&format!(
        "{{\"share\": \"manual\", \"mine\": \"{padding}\"}}\n"
    ));
    let plan = preview();
    assert!(plan.plan_fingerprint.is_some());
    assert_eq!(
        review_lines(&plan).last().map(String::as_str),
        Some(LEFT_WITHOUT_REASON)
    );
}

#[cfg(unix)]
#[test]
fn a_linked_opencode_json_beside_files_to_create_is_named_as_left_without_its_texts_reason() {
    let env = Isolated::new("mixed-link");
    let target = env.base.join("elsewhere/opencode.json");
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, COMMENTED).unwrap();
    fs::create_dir_all(env.config().parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&target, env.config()).unwrap();
    let plan = preview();
    assert!(plan.plan_fingerprint.is_some());
    assert_eq!(
        review_lines(&plan).last().map(String::as_str),
        Some(LEFT_WITHOUT_REASON)
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), COMMENTED);
}
