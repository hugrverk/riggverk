//! The Playwright config file earlier versions installed (`~/.config/playwright-mcp/config.json`)
//! and passed to the server with `--config`. This version passes every setting on the command
//! line and installs no such file. One that is left is removed while its bytes are the app's and
//! no config the app knows still names it; this module answers the second half.
//!
//! The answer leans one way on purpose: a file that stays costs nothing, and a file removed while
//! an entry still passes it stops that entry's server. Anything that cannot be read or parsed
//! counts as naming the file.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::artifact_registry::ArtifactId;

/// Largest config read for the path; a larger one counts as naming it.
const MAX_CONFIG_BYTES: u64 = 4 * 1024 * 1024;
/// The default file name with its folder, as a `~` or `$HOME` spelling of the path ends too.
const DEFAULT_TAIL: &str = "playwright-mcp/config.json";

/// A config file that may hold a Playwright entry, and the path of the app's own entry in it
/// when the app writes one there.
struct Candidate {
    path: PathBuf,
    artifact: Option<ArtifactId>,
    entry: Option<[&'static str; 2]>,
}

/// Whether a config file the app knows may still pass the file at `dest` to Playwright.
///
/// `rewritten` lists the artifacts whose file the plan in hand writes with the entry of this
/// version (an install write, its target on): in such a file the app's own entry does not count,
/// since the same apply replaces it with one that names no file. Every other mention counts, and
/// so does the app's entry in a file the plan leaves alone.
pub(crate) fn still_named(
    home: &Path,
    workspace_root: &Path,
    dest: &Path,
    rewritten: &[ArtifactId],
) -> bool {
    let needles = needles(dest);
    candidates(home, workspace_root)
        .into_iter()
        .any(|candidate| {
            let own_entry = candidate.entry.filter(|_| {
                candidate
                    .artifact
                    .as_ref()
                    .is_some_and(|artifact| rewritten.contains(artifact))
            });
            names(&candidate.path, &needles, own_entry)
        })
}

fn candidates(home: &Path, workspace_root: &Path) -> Vec<Candidate> {
    let mut found = Vec::new();
    let mut push = |artifact: ArtifactId, entry: Option<[&'static str; 2]>| {
        if let Ok(path) = artifact.resolve_dest(home, workspace_root) {
            found.push(Candidate {
                path,
                artifact: Some(artifact),
                entry,
            });
        }
    };
    push(ArtifactId::OpenCodeConfig, Some(["mcp", "playwright"]));
    push(ArtifactId::CursorMcp, Some(["mcpServers", "playwright"]));
    // The bundle shipped a Codex snippet with the pair for the user to paste.
    push(ArtifactId::CodexConfig, None);
    for harness in crate::light_harness::light_harnesses() {
        if let Some(id) = crate::light_harness::LightHarnessId::new(harness.id) {
            if id.mcp().is_some() {
                push(ArtifactId::HarnessMcp(id), None);
            }
        }
    }
    // OpenCode also reads a `.jsonc` beside the file the app writes.
    found.push(Candidate {
        path: crate::platform_paths::opencode_config_dir(home).join("opencode.jsonc"),
        artifact: None,
        entry: None,
    });
    found
}

/// The spellings of `dest` looked for: the path itself, the default tail, and the file name with
/// its folder (the tail of any other spelling of a path set by `PLAYWRIGHT_MCP_CONFIG_PATH`: with
/// `~`, `$HOME`, a relative start). Each with `/` and with `\`, and as a JSON or TOML string
/// escapes them (`\\`, `\/`).
fn needles(dest: &Path) -> Vec<String> {
    let mut spellings = vec![
        dest.to_string_lossy().into_owned(),
        DEFAULT_TAIL.to_string(),
    ];
    if let (Some(folder), Some(name)) = (dest.parent().and_then(Path::file_name), dest.file_name())
    {
        spellings.push(format!(
            "{}/{}",
            folder.to_string_lossy(),
            name.to_string_lossy()
        ));
    }
    let mut needles = Vec::new();
    for spelling in spellings {
        let backslashes = spelling.replace('/', "\\");
        needles.push(spelling.replace('/', "\\/"));
        needles.push(backslashes.replace('\\', "\\\\"));
        needles.push(backslashes);
        needles.push(spelling);
    }
    needles.sort();
    needles.dedup();
    needles
}

fn mentions(text: &str, needles: &[String]) -> bool {
    needles.iter().any(|needle| text.contains(needle.as_str()))
}

/// Whether the file at `path` names the config file. With `own_entry`, the value at that path of
/// the parsed file is left out.
fn names(path: &Path, needles: &[String], own_entry: Option<[&str; 2]>) -> bool {
    let text = match read_bounded(path) {
        Contents::Absent => return false,
        Contents::Unreadable => return true,
        Contents::Text(text) => text,
    };
    // A JSON file can spell the path with escapes the text search does not see (`\/`,
    // `\u002f`), so its strings are searched too when it parses.
    let parsed = serde_json::from_str::<serde_json::Value>(&text).ok();
    let in_text = mentions(&text, needles);
    let in_strings = parsed
        .as_ref()
        .is_some_and(|value| any_string_mentions(value, needles));
    if !in_text && !in_strings {
        return false;
    }
    let (Some([root, entry]), Some(mut value)) = (own_entry, parsed) else {
        return true;
    };
    if let Some(servers) = value.get_mut(root).and_then(|v| v.as_object_mut()) {
        servers.remove(entry);
    }
    any_string_mentions(&value, needles)
}

fn any_string_mentions(value: &serde_json::Value, needles: &[String]) -> bool {
    match value {
        serde_json::Value::String(text) => mentions(text, needles),
        serde_json::Value::Array(items) => {
            items.iter().any(|item| any_string_mentions(item, needles))
        }
        serde_json::Value::Object(map) => map
            .iter()
            .any(|(key, item)| mentions(key, needles) || any_string_mentions(item, needles)),
        _ => false,
    }
}

enum Contents {
    Absent,
    Unreadable,
    Text(String),
}

/// The text of a regular file of at most [`MAX_CONFIG_BYTES`], read through a link if it is one:
/// the file is only read, and a linked config can name the path like any other.
fn read_bounded(path: &Path) -> Contents {
    if std::fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
        return Contents::Absent;
    }
    // Looked at before it is opened: opening a pipe would wait for a writer.
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file()) {
        return Contents::Unreadable;
    }
    let Ok(file) = std::fs::File::open(path) else {
        return Contents::Unreadable;
    };
    let mut bytes = Vec::new();
    if file
        .take(MAX_CONFIG_BYTES + 1)
        .read_to_end(&mut bytes)
        .is_err()
        || bytes.len() as u64 > MAX_CONFIG_BYTES
    {
        return Contents::Unreadable;
    }
    Contents::Text(String::from_utf8_lossy(&bytes).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("aw-earlier-playwright-{label}-{nanos}"));
        std::fs::create_dir_all(&dir).expect("temp dir");
        dir
    }

    const DEST: &str = "/home/someone/.config/playwright-mcp/config.json";

    fn named(text: &str, own_entry: Option<[&str; 2]>) -> bool {
        let dir = temp("names");
        let path = dir.join("config");
        std::fs::write(&path, text).expect("write");
        let result = names(&path, &needles(Path::new(DEST)), own_entry);
        let _ = std::fs::remove_dir_all(dir);
        result
    }

    #[test]
    fn an_absent_file_names_nothing_and_an_unreadable_one_counts() {
        let dir = temp("absent");
        let needles = needles(Path::new(DEST));
        assert!(!names(&dir.join("none.json"), &needles, None));
        // A folder in the file's place cannot be read as a config.
        assert!(names(&dir, &needles, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_path_counts_in_any_spelling_and_other_text_does_not() {
        assert!(named(&format!("args = [\"--config\", \"{DEST}\"]"), None));
        assert!(named(
            "args = [\"--config\", \"~/.config/playwright-mcp/config.json\"]",
            None
        ));
        assert!(named(
            r#"{"args": ["D:\\tools\\.config\\playwright-mcp\\config.json"]}"#,
            None
        ));
        // Spelled with JSON escapes, which only the parsed strings show.
        assert!(named(
            r#"{"args": ["~\/.config\/playwright-mcp\/config.json"]}"#,
            None
        ));
        assert!(named(
            r#"{"args": ["~/.config/playwright-mcp\u002fconfig.json"]}"#,
            None
        ));
        assert!(!named("args = [\"--browser\", \"chrome\"]", None));
        assert!(!named("{\"mcp\": {\"playwright\": {}}}", None));
    }

    #[test]
    fn the_apps_own_entry_is_left_out_only_where_asked_and_only_that_entry() {
        let own = format!(r#"{{"mcp": {{"playwright": {{"command": ["--config", "{DEST}"]}}}}}}"#);
        assert!(named(&own, None));
        assert!(!named(&own, Some(["mcp", "playwright"])));
        // Another entry that names the file still counts.
        let two = format!(
            r#"{{"mcp": {{"playwright": {{"command": ["{DEST}"]}}, "mine": {{"command": ["{DEST}"]}}}}}}"#
        );
        assert!(named(&two, Some(["mcp", "playwright"])));
        // So does a file that is not strict JSON: its entries cannot be told apart.
        let commented = format!("// mine\n{own}");
        assert!(named(&commented, Some(["mcp", "playwright"])));
    }

    #[test]
    fn a_path_set_elsewhere_counts_by_its_last_two_parts_in_any_spelling() {
        let dest = Path::new("/srv/tools/pw/settings.json");
        let needles = needles(dest);
        for text in [
            "args = [\"/srv/tools/pw/settings.json\"]",
            "args = [\"$TOOLS/pw/settings.json\"]",
            r#"{"args": ["..\\pw\\settings.json"]}"#,
        ] {
            assert!(mentions(text, &needles), "{text}");
        }
        assert!(!mentions("args = [\"settings.json\"]", &needles));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_config_is_read_through_the_link() {
        let dir = temp("link");
        let target = dir.join("real.toml");
        std::fs::write(&target, format!("args = [\"{DEST}\"]")).expect("write");
        let link = dir.join("config.toml");
        std::os::unix::fs::symlink(&target, &link).expect("link");
        assert!(names(&link, &needles(Path::new(DEST)), None));
        let _ = std::fs::remove_dir_all(dir);
    }
}
