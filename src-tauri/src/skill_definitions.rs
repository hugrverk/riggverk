//! Optional, signed, data-only additions to the built-in skill-file denylist.
//! No URLs, executable rules, telemetry or background fetches.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::Path, sync::OnceLock};
use tauri_plugin_updater::{Updater, UpdaterExt};

use crate::{
    setup_transaction::{self, PreviewPurpose},
    state_json::{self, Stored},
};

const FILE: &str = "skill-definitions.json";
const LIMIT: u64 = 96 * 1024;
const INVALID: &str = "Cannot verify the skill definitions. Use an intact, signed Riggverk list.";
const FORMAT: &str = "riggverk-skill-hashes/v1";
static VERIFIER: OnceLock<Updater> = OnceLock::new();

pub fn initialize<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if crate::app_update::configured(app.config()) {
        // Offline verifier only. Definition versions live below all app releases.
        // Never put this verifier or its metadata in the app's update state.
        if let Ok(verifier) = app
            .updater_builder()
            .target("skill-definitions")
            .version_comparator(|_, release| {
                release.version.major == 0
                    && release.version.minor == 0
                    && release.version.patch > 0
            })
            .build()
        {
            let _ = VERIFIER.set(verifier);
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    payload: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    format: String,
    revision: u32,
    sha256: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Definitions {
    pub revision: u32,
    pub identity: String,
    hashes: BTreeSet<String>,
}

impl Definitions {
    pub fn check(&self, digest: &str) -> Result<(), String> {
        if crate::skill_security::DENIED.contains(&digest) {
            return Err(crate::skill_security::BLOCK.into());
        }
        if self.hashes.contains(digest) {
            return Err("Blocked by signed skill definitions: exact file match.".into());
        }
        Ok(())
    }
    pub fn check_report(&self, report: &crate::skill_security::Report) -> Result<(), String> {
        for (hash, _) in report.files.values() {
            self.check(hash)?;
        }
        Ok(())
    }
}

// restore_update requires signed-version validation. This metadata never leaves
// this function and Update::verify does no network or installation.
fn verify(envelope: &Envelope, revision: u32) -> Result<(), String> {
    let verifier = VERIFIER.get().ok_or(INVALID)?;
    let metadata = serde_json::json!({
        "version":format!("0.0.{revision}"),
        "url":"https://invalid.invalid/never-downloaded",
        "signature":envelope.signature
    });
    let update = verifier
        .restore_update(metadata)
        .map_err(|_| INVALID)?
        .ok_or(INVALID)?;
    update
        .verify(envelope.payload.as_bytes())
        .map_err(|_| INVALID.to_owned())
}

fn decode(
    document: &str,
    verify: impl FnOnce(&Envelope, u32) -> Result<(), String>,
) -> Result<Definitions, String> {
    if document.len() > LIMIT as usize {
        return Err(INVALID.into());
    }
    let envelope: Envelope = serde_json::from_str(document).map_err(|_| INVALID)?;
    if envelope.signature.is_empty()
        || envelope.signature.len() > 4096
        || !envelope.signature.is_ascii()
    {
        return Err(INVALID.into());
    }
    let body: Payload = serde_json::from_str(&envelope.payload).map_err(|_| INVALID)?;
    if body.format != FORMAT || body.revision == 0 || body.sha256.len() > 1024 {
        return Err(INVALID.into());
    }
    verify(&envelope, body.revision)?;
    let mut hashes = BTreeSet::new();
    for digest in body.sha256 {
        if digest.len() != 64
            || !digest
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            || !hashes.insert(format!("sha256:{digest}"))
        {
            return Err(INVALID.into());
        }
    }
    Ok(Definitions {
        revision: body.revision,
        identity: crate::stable_digest::bytes(envelope.payload.as_bytes()),
        hashes,
    })
}

pub(crate) fn load(root: &Path) -> Result<Definitions, String> {
    match state_json::read_text(root, FILE, "skill definitions", LIMIT) {
        Stored::Absent => Ok(Definitions::default()),
        Stored::Usable(raw) => decode(&raw, verify),
        _ => Err(INVALID.into()),
    }
}

#[derive(Serialize)]
pub struct Status {
    revision: u32,
    additional: usize,
    builtin: usize,
    verification_available: bool,
}
fn status(list: &Definitions) -> Status {
    Status {
        revision: list.revision,
        additional: list.hashes.len(),
        builtin: crate::skill_security::BUILTIN_COUNT,
        verification_available: VERIFIER.get().is_some(),
    }
}

#[derive(Serialize)]
pub struct Preview {
    current: Status,
    next: Status,
    added: usize,
    removed: usize,
    token: String,
}

fn change(current: &Definitions, next: &Definitions) -> Result<String, String> {
    if next.revision <= current.revision {
        return Err("Only a newer signed revision can replace the current list.".into());
    }
    setup_transaction::stable_fingerprint(&[current.identity.clone(), next.identity.clone()])
}

#[tauri::command(async)]
pub fn get_skill_definitions() -> Result<Status, String> {
    Ok(status(&load(
        &crate::commands::setup_workspace_target_path()?,
    )?))
}

#[tauri::command(async)]
pub fn preview_skill_definitions(document: String) -> Result<Preview, String> {
    let root = crate::commands::setup_workspace_target_path()?;
    let current = load(&root)?;
    let next = decode(&document, verify)?;
    let token = setup_transaction::issue_preview_token(
        &root,
        &change(&current, &next)?,
        PreviewPurpose::Definitions,
        &[],
    )?;
    Ok(Preview {
        current: status(&current),
        next: status(&next),
        added: next.hashes.difference(&current.hashes).count(),
        removed: current.hashes.difference(&next.hashes).count(),
        token,
    })
}

#[tauri::command(async)]
pub fn apply_skill_definitions(document: String, token: String) -> Result<Status, String> {
    let _lock = crate::mutation_lock::acquire()?;
    let _guard = crate::setup_mutation_guard::try_acquire_setup_mutation_guard()?;
    let root = crate::commands::workspace_target_for_write()?;
    let current = load(&root)?;
    let next = decode(&document, verify)?;
    setup_transaction::validate_preview_token(
        &token,
        &root,
        &change(&current, &next)?,
        PreviewPurpose::Definitions,
        &[],
    )?;
    setup_transaction::consume_preview_token(&token)?;
    crate::managed_state::ensure_data_folder(&root)?;
    crate::safe_filesystem::write_private_regular_file_atomic(
        &state_json::state_path(&root, FILE),
        document.as_bytes(),
        &root,
    )
    .map_err(|_| "Could not save the verified list.")?;
    Ok(status(&next))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn document(revision: u32, values: Vec<&str>) -> String {
        let payload =
            serde_json::json!({"format":FORMAT,"revision":revision,"sha256":values}).to_string();
        serde_json::json!({"payload":payload,"signature":"invalid-test-signature"}).to_string()
    }
    #[test]
    fn exact_bytes_and_revision_are_bound_and_invalid_signatures_fail_closed() {
        let hash = "a".repeat(64);
        let raw = document(3, vec![&hash]);
        assert!(decode(&raw, verify).is_err());
        let approved = decode(&raw, |envelope, rev| {
            assert_eq!(rev, 3);
            assert!(envelope.payload.contains(&hash));
            Ok(())
        })
        .unwrap();
        assert!(approved.check(&format!("sha256:{hash}")).is_err());
        let old = decode(&document(2, vec![]), |_, _| Ok(())).unwrap();
        assert!(change(&approved, &old).is_err());
        assert!(change(&approved, &approved).is_err());
        assert!(change(&old, &approved).is_ok());
        for malformed in [
            document(0, vec![]),
            document(1, vec!["partial"]),
            document(1, vec![&hash, &hash]),
            raw.replace(FORMAT, "unknown"),
            raw.replace("sha256", "instructions"),
        ] {
            assert!(decode(&malformed, |_, _| Ok(())).is_err());
        }
    }
}
