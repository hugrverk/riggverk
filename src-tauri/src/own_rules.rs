//! The user's own rules in every agent: `.riggverk/own-rules.json` in the data folder.
//!
//! Off by default (no file). With a source agent chosen, the user's own text in that agent's rules
//! file (everything outside the app's block, or the whole file when it has none) becomes a last
//! `## Your own rules` section of the managed block in every other rules file the app writes, and of
//! the Cursor User Rules text. It is part of the block like the comment policy's section: the
//! reviewed Update writes it, an undo puts the previous block back, a hand edit inside it is an edit
//! of the block, and uninstall takes it out with the block. The source file never gets the section.
//!
//! The file is a user choice outside any transaction: an undo leaves it, and uninstall never deletes
//! it. A file that exists and cannot be used fails closed: the rules plans are unavailable until the
//! user fixes or removes it, and nothing here overwrites it. A source file that cannot be read fails
//! the other rules files closed the same way, with a fixed phrase, and never the source's own.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::agent_targets::HarnessId;
use crate::artifact_registry::ArtifactId;
use crate::light_harness::LightHarnessId;

/// File name inside the state folder (see `workspace_layout::state_file`).
pub const OWN_RULES_FILE: &str = "own-rules.json";
const SCHEMA_VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 4 * 1024;
/// Largest source rules file read for the user's own text.
pub const MAX_SOURCE_BYTES: u64 = 256 * 1024;

/// Why an `own-rules.json` that is in the way cannot be used.
pub const UNUSABLE: &str = "own-rules.json cannot be read; fix or remove it";
pub const FOREIGN: &str =
    "own-rules.json was written by another version of Riggverk; update the app or move the file away";

/// Heading of the section the other rules files get.
pub const SECTION_HEADING: &str = "## Your own rules";

/// The agents whose rules file can be the source: those the app writes a rules file for. Grok reads
/// Claude Code's file and Cursor has no file.
pub const SOURCES: [HarnessId; 7] = [
    HarnessId::Claude,
    HarnessId::Codex,
    HarnessId::OpenCode,
    HarnessId::Copilot,
    HarnessId::Pi,
    HarnessId::Kilo,
    HarnessId::Antigravity,
];

/// The rules artifact of a source agent.
pub fn rules_artifact(source: HarnessId) -> Option<ArtifactId> {
    match source {
        HarnessId::Claude => Some(ArtifactId::ClaudeRules),
        HarnessId::Codex => Some(ArtifactId::CodexRules),
        HarnessId::OpenCode => Some(ArtifactId::OpenCodeRules),
        other if SOURCES.contains(&other) => {
            LightHarnessId::new(other).map(ArtifactId::HarnessRules)
        }
        _ => None,
    }
}

fn label(source: HarnessId) -> &'static str {
    match source {
        HarnessId::Claude => "Claude Code",
        HarnessId::Codex => "Codex",
        HarnessId::OpenCode => "OpenCode",
        HarnessId::Copilot => "GitHub Copilot",
        HarnessId::Pi => "Pi",
        HarnessId::Kilo => "Kilo Code",
        HarnessId::Antigravity => "Antigravity",
        HarnessId::Cursor => "Grok Build desktop",
        HarnessId::Grok => "Grok Build CLI",
    }
}

/// The chosen source and the user's own text there.
#[derive(Debug, Clone)]
pub struct OwnRules {
    pub source: HarnessId,
    /// The source rules file, as `~/...`.
    pub shown: String,
    /// The user's own text: LF line ends, no blank lines around it; empty when there is none. An
    /// error is a fixed phrase that quotes nothing of the file.
    pub text: Result<String, String>,
}

impl OwnRules {
    /// Whether `artifact` is the source file itself, which never gets the section.
    pub fn is_source(&self, artifact: &ArtifactId) -> bool {
        rules_artifact(self.source).as_ref() == Some(artifact)
    }

    /// Lines of the user's own text, for the Library.
    pub fn lines(&self) -> usize {
        self.text
            .as_ref()
            .map(|text| text.lines().filter(|line| !line.trim().is_empty()).count())
            .unwrap_or(0)
    }
}

/// What `own-rules.json` holds: the source agent, or `null` for off.
#[derive(Debug, Serialize, Deserialize)]
struct Document {
    schema_version: u32,
    source: serde_json::Value,
}

enum Stored {
    Absent,
    Usable(Option<HarnessId>),
    Foreign,
    Unusable,
}

fn path_of(workspace_root: &Path) -> PathBuf {
    crate::workspace_layout::state_file(workspace_root, OWN_RULES_FILE)
}

fn read_stored(workspace_root: &Path) -> Stored {
    let path = path_of(workspace_root);
    if crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, "own rules").is_err()
        || crate::path_safety::reject_symlink(&path, "own rules").is_err()
    {
        return Stored::Unusable;
    }
    let meta = match fs::metadata(&path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Stored::Absent,
        Err(_) => return Stored::Unusable,
    };
    if !meta.is_file() || meta.len() > MAX_FILE_BYTES {
        return Stored::Unusable;
    }
    let Some(document) = fs::read_to_string(&path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Document>(&raw).ok())
    else {
        return Stored::Unusable;
    };
    if document.schema_version != SCHEMA_VERSION {
        return Stored::Foreign;
    }
    match serde_json::from_value::<Option<HarnessId>>(document.source) {
        Ok(Some(source)) if !SOURCES.contains(&source) => Stored::Unusable,
        Ok(source) => Stored::Usable(source),
        Err(_) => Stored::Unusable,
    }
}

/// The chosen source agent; `None` is off (also with no file). A file that cannot be used is an
/// error with a fixed phrase.
pub fn load_choice(workspace_root: &Path) -> Result<Option<HarnessId>, String> {
    match read_stored(workspace_root) {
        Stored::Absent => Ok(None),
        Stored::Usable(source) => Ok(source),
        Stored::Foreign => Err(FOREIGN.to_string()),
        Stored::Unusable => Err(UNUSABLE.to_string()),
    }
}

/// Chooses `source`, or off with `None`. Writes only `own-rules.json`, and nothing when the choice
/// would not change (off with no file included). Refuses a file it cannot use, so a choice it cannot
/// read is never overwritten.
pub fn set(workspace_root: &Path, source: Option<HarnessId>) -> Result<(), String> {
    if let Some(source) = source {
        if !SOURCES.contains(&source) {
            return Err(format!("{} has no rules file to copy from", label(source)));
        }
    }
    if load_choice(workspace_root)? == source {
        return Ok(());
    }
    let document = Document {
        schema_version: SCHEMA_VERSION,
        source: serde_json::to_value(source)
            .map_err(|error| format!("serialize own rules: {error}"))?,
    };
    let raw = serde_json::to_vec_pretty(&document)
        .map_err(|error| format!("serialize own rules: {error}"))?;
    crate::managed_state::ensure_data_folder(workspace_root)?;
    crate::safe_filesystem::write_regular_file_atomic(
        &path_of(workspace_root),
        &raw,
        workspace_root,
    )
    .map_err(|error| format!("write own rules: {error}"))
}

/// The choice and the user's own text in the source file, read once for every rules file that
/// renders from the same sources. `Ok(None)` while off.
pub fn load(workspace_root: &Path, home: Option<&Path>) -> Result<Option<OwnRules>, String> {
    let Some(source) = load_choice(workspace_root)? else {
        return Ok(None);
    };
    let artifact = rules_artifact(source).ok_or_else(|| UNUSABLE.to_string())?;
    let Some(home) = home else {
        return Ok(Some(OwnRules {
            source,
            shown: label(source).to_string(),
            text: Err("the home folder is unavailable".to_string()),
        }));
    };
    let path = match artifact.resolve_dest(home, workspace_root) {
        Ok(path) => path,
        Err(_) => {
            return Ok(Some(OwnRules {
                source,
                shown: label(source).to_string(),
                text: Err(format!("{}'s rules file cannot be found", label(source))),
            }))
        }
    };
    let shown = crate::skill_loads::display_path(&path, home);
    let text = read_own_text(&artifact, &path).map_err(|why| format!("{shown} {why}"));
    Ok(Some(OwnRules {
        source,
        shown,
        text,
    }))
}

fn read_own_text(artifact: &ArtifactId, path: &Path) -> Result<String, &'static str> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(String::new()),
        Err(_) => return Err("cannot be read"),
    };
    if meta.file_type().is_symlink() {
        return Err("is a link; links are not followed");
    }
    if !meta.is_file() {
        return Err("is not a regular file");
    }
    if meta.len() > MAX_SOURCE_BYTES {
        return Err("is larger than 256 KB");
    }
    // Opened without following a link and without waiting on a pipe, then checked again: the
    // file may have been swapped since the look above.
    let file = open_no_follow(path).map_err(|_| "cannot be read")?;
    let opened = file.metadata().map_err(|_| "cannot be read")?;
    if !opened.is_file() {
        return Err("is not a regular file");
    }
    let mut bytes = Vec::new();
    file.take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "cannot be read")?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err("is larger than 256 KB");
    }
    let text = String::from_utf8(bytes).map_err(|_| "is not UTF-8 text")?;
    let own = own_text(artifact, &text)?;
    hidden_characters(&own)?;
    Ok(own)
}

/// Refuses a control character (but tab) or a character that shows as nothing in the user's own
/// text (the set the routing reader refuses, [`crate::pack_routing::is_invisible_in_routing`]): a diff
/// shows nothing for it, so the review that copies it into every other agent would too. Two emoji
/// characters are allowed: the zero-width joiner, and a text or emoji presentation selector (U+FE0E,
/// U+FE0F) right after a visible character that is not ASCII, as in U+2764 U+FE0F.
fn hidden_characters(text: &str) -> Result<(), &'static str> {
    let invisible = |c: char| c != '\u{200D}' && crate::pack_routing::is_invisible_in_routing(c);
    let mut previous: Option<char> = None;
    for c in text.chars() {
        let presentation_of_visible = matches!(c, '\u{FE0E}' | '\u{FE0F}')
            && previous.is_some_and(|p| {
                !p.is_ascii()
                    && !p.is_control()
                    && !p.is_whitespace()
                    && p != '\u{200D}'
                    && !crate::pack_routing::is_invisible_in_routing(p)
            });
        if (c.is_control() && c != '\t' && c != '\n') || (invisible(c) && !presentation_of_visible)
        {
            return Err(
                "holds a control or invisible character a diff would not show; remove it there",
            );
        }
        previous = Some(c);
    }
    Ok(())
}

/// The first line (1-based) of `text` with an `@` that Claude Code reads as a file import: one at the
/// start of a word, outside code fences and code spans. Code spans follow CommonMark within a line: a
/// run of N backticks opens a span only when a later run of exactly N closes it, an unclosed run is
/// literal text, and a backslash outside a span makes the punctuation after it literal. A closed span
/// counts as a word break, since the text after it starts anew for a Markdown reader. A span may also
/// close on a later line of the same paragraph, so after a line that leaves a run unclosed every `@`
/// at a word start or right after a backtick, inside a span or not, counts until a blank line or a
/// fence.
fn claude_import_line(text: &str) -> Option<usize> {
    let mut fence: Option<crate::rules_block::Fence> = None;
    let mut dangling = false;
    for (index, line) in text.lines().enumerate() {
        if let Some(open) = &fence {
            if open.closed_by(line) {
                fence = None;
            }
            continue;
        }
        if let Some(opened) = crate::rules_block::Fence::opened_by(line) {
            fence = Some(opened);
            dangling = false;
            continue;
        }
        if line.trim().is_empty() {
            dangling = false;
            continue;
        }
        let scan = scan_line(line);
        if scan.import_outside_code || (dangling && at_word_or_backtick(line)) {
            return Some(index + 1);
        }
        dangling |= scan.unclosed_run;
    }
    None
}

/// Whether `line` holds an `@` at its start or after whitespace or a backtick, code spans included.
fn at_word_or_backtick(line: &str) -> bool {
    let mut previous = ' ';
    line.chars().any(|c| {
        let found = c == '@' && (previous.is_whitespace() || previous == '`');
        previous = c;
        found
    })
}

/// What [`claude_import_line`] reads from one line outside a fence.
struct LineScan {
    /// A word-start `@` outside every code span of the line.
    import_outside_code: bool,
    /// A backtick run outside a span that no later run of the line closes.
    unclosed_run: bool,
}

fn scan_line(line: &str) -> LineScan {
    let chars: Vec<char> = line.chars().collect();
    let run_at = |start: usize| chars[start..].iter().take_while(|&&c| c == '`').count();
    let mut scan = LineScan {
        import_outside_code: false,
        unclosed_run: false,
    };
    let mut previous = ' ';
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && chars.get(i + 1).is_some_and(char::is_ascii_punctuation) {
            previous = chars[i + 1];
            i += 2;
            continue;
        }
        if c != '`' {
            if c == '@' && previous.is_whitespace() {
                scan.import_outside_code = true;
            }
            previous = c;
            i += 1;
            continue;
        }
        let n = run_at(i);
        // The span closes at the next maximal run of exactly n backticks.
        let mut j = i + n;
        let close = loop {
            if j >= chars.len() {
                break None;
            }
            if chars[j] != '`' {
                j += 1;
                continue;
            }
            let m = run_at(j);
            if m == n {
                break Some(j);
            }
            j += m;
        };
        match close {
            Some(close) => {
                previous = ' ';
                i = close + n;
            }
            None => {
                scan.unclosed_run = true;
                previous = '`';
                i += n;
            }
        }
    }
    scan
}

#[cfg(unix)]
fn open_no_follow(path: &Path) -> std::io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

#[cfg(not(unix))]
fn open_no_follow(path: &Path) -> std::io::Result<fs::File> {
    fs::File::open(path)
}

/// The user's own text in the rules file `text` of `artifact`: everything outside the app's block,
/// or the whole file when it has none. A file without a block that is a rules file an earlier
/// version installed whole holds nothing of the user's.
pub(crate) fn own_text(artifact: &ArtifactId, text: &str) -> Result<String, &'static str> {
    match crate::rules_block::parse(text) {
        Ok(Some(file)) => {
            let parts: Vec<String> = [file.prefix, file.suffix]
                .iter()
                .map(|part| normalize(part))
                .filter(|part| !part.is_empty())
                .collect();
            Ok(parts.join("\n\n"))
        }
        Ok(None) => {
            let digest = crate::rules_block::installed_managed_digest(text.as_bytes());
            if crate::managed_bootstrap::approved_rules_base_digest(artifact, &digest) {
                Ok(String::new())
            } else {
                Ok(normalize(text.strip_prefix('\u{feff}').unwrap_or(text)))
            }
        }
        Err(_) => Err("has Riggverk markers that cannot be read"),
    }
}

/// LF line ends and no blank lines before or after; inner lines as they are.
fn normalize(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|line| !line.trim().is_empty());
    let last = lines.iter().rposition(|line| !line.trim().is_empty());
    match (first, last) {
        (Some(first), Some(last)) => lines[first..=last]
            .iter()
            .map(|line| line.trim_end())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// `composed` with the user's own `text` as its last section; `composed` as it is when there is
/// none. Refused when the block would not read back as written (an open code fence in the text would
/// hide the block's END marker).
pub(crate) fn with_section(composed: &str, own: &OwnRules, text: &str) -> Result<String, String> {
    if text.is_empty() {
        return Ok(composed.to_string());
    }
    let mut out = composed.trim_end_matches(['\n', '\r']).to_string();
    out.push_str("\n\n");
    out.push_str(SECTION_HEADING);
    out.push_str("\n\n<!-- Copied by Riggverk from your ");
    out.push_str(label(own.source));
    out.push_str(" rules. Edit them there: a change here is a conflict. -->\n\n");
    out.push_str(text);
    out.push('\n');
    let rendered = crate::rules_block::render_new(&out);
    match crate::rules_block::parse(&rendered) {
        Ok(Some(file))
            if crate::rules_block::body_digest(file.body)
                == crate::rules_block::body_digest(&out) =>
        {
            Ok(out)
        }
        _ => Err(format!(
            "the own rules in {} would break the rules block; close every code fence there",
            own.shown
        )),
    }
}

/// The section for every rules file but the source's: `composed` with it, or the reason the user's
/// own text cannot be used.
pub(crate) fn compose_for(
    artifact: Option<&ArtifactId>,
    composed: String,
    own: Option<&OwnRules>,
) -> Result<String, String> {
    let Some(own) = own else {
        return Ok(composed);
    };
    if artifact.is_some_and(|artifact| own.is_source(artifact)) {
        return Ok(composed);
    }
    let text = own.text.as_ref().map_err(String::clone)?;
    // In another agent's file `@path` is text; in Claude Code's (Grok reads it too) it imports the
    // file into every session, which a diff of the copied text would not show.
    if artifact == Some(&ArtifactId::ClaudeRules) {
        if let Some(line) = claude_import_line(text) {
            return Err(format!(
                "line {line} of the own rules in {} holds an @ that Claude Code reads as a file import; put it in backticks there",
                own.shown
            ));
        }
    }
    with_section(&composed, own, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(text: &str) -> OwnRules {
        OwnRules {
            source: HarnessId::Claude,
            shown: "~/.claude/CLAUDE.md".to_string(),
            text: Ok(text.to_string()),
        }
    }

    #[test]
    fn the_own_text_is_what_lies_outside_the_block_or_the_whole_file() {
        let block = crate::rules_block::render_new("# Base\n");
        let file = format!("Above.\r\n\r\n{block}\n\nBelow.\n  \n");
        assert_eq!(
            own_text(&ArtifactId::ClaudeRules, &file).expect("own"),
            "Above.\n\nBelow."
        );
        assert_eq!(
            own_text(&ArtifactId::ClaudeRules, "\u{feff}\n\nMine only.\n").expect("own"),
            "Mine only."
        );
        assert_eq!(
            own_text(&ArtifactId::ClaudeRules, "\n \n").expect("own"),
            ""
        );
        let broken = format!("{block}{block}");
        assert!(own_text(&ArtifactId::ClaudeRules, &broken).is_err());
    }

    #[test]
    fn the_section_goes_last_and_the_block_reads_back_as_written() {
        let out =
            with_section("# Base\n\nBody.\n", &own("- Use tabs."), "- Use tabs.").expect("section");
        assert!(out.starts_with("# Base\n\nBody.\n\n## Your own rules\n\n<!-- Copied by Riggverk"));
        assert!(out.ends_with("-->\n\n- Use tabs.\n"));
        assert_eq!(
            with_section("# Base\n", &own(""), "").expect("none"),
            "# Base\n"
        );
        // A marker line inside a closed fence stays text.
        let fenced = "```\n<!-- END RIGGVERK BASE -->\n```";
        assert!(with_section("# Base\n", &own(fenced), fenced).is_ok());
        // An open fence would hide the block's END.
        let open = "```\nunclosed";
        let refused = with_section("# Base\n", &own(open), open).expect_err("refused");
        assert!(refused.contains("close every code fence"), "{refused}");
    }

    #[test]
    fn an_at_that_claude_code_would_import_is_refused_for_claudes_file_only() {
        let mut codex = own("x");
        codex.source = HarnessId::Codex;
        codex.shown = "~/.codex/AGENTS.md".to_string();
        for (text, line) in [
            ("- Notes go in @notes/today.md.", Some(1)),
            ("Intro.\n@~/.config/foo", Some(2)),
            ("- Mail me at a@b.se.", None),
            ("- Use `@decorators` sparingly.", None),
            ("```\n@inside a fence\n```", None),
            // A span closes only at a run of as many backticks as opened it.
            ("- Run `git log @x` first.", None),
            ("- Write `` ` @x `` there.", None),
            ("- \\\\`code @x` here.", None),
            ("- `a` @x `b`", Some(1)),
            ("- `` a ` @x", Some(1)),
            ("- `a\\` @x", Some(1)),
            ("- `x`@notes/today.md", Some(1)),
            // A run left open may close on a later line of the paragraph, but not past a blank line.
            ("a `\nb ` @x `", Some(2)),
            ("a `\nb `@x` c", Some(2)),
            ("a `\nb`@x", Some(2)),
            ("a `\nb \\`@x", Some(2)),
            ("a `\n\nUse `@x` here.", None),
        ] {
            assert_eq!(claude_import_line(text), line, "{text}");
            codex.text = Ok(text.to_string());
            let claude = compose_for(
                Some(&ArtifactId::ClaudeRules),
                "# Base\n".into(),
                Some(&codex),
            );
            assert_eq!(claude.is_err(), line.is_some(), "{text}: {claude:?}");
            assert!(compose_for(
                Some(&ArtifactId::OpenCodeRules),
                "# Base\n".into(),
                Some(&codex)
            )
            .is_ok());
        }
        // CommonMark leaves each `@` below outside any code span: an unmatched backtick, a
        // backslash-escaped backtick and a double-backtick span that holds a single backtick.
        let mut missed = Vec::new();
        for text in [
            "Use ` for code @notes/today.md",
            "\\` @notes/today.md",
            "``a`b`` @notes/today.md",
        ] {
            codex.text = Ok(text.to_string());
            let claude = compose_for(
                Some(&ArtifactId::ClaudeRules),
                "# Base\n".into(),
                Some(&codex),
            );
            if claude_import_line(text) != Some(1) || claude.is_ok() {
                missed.push(format!(
                    "{text:?}: line {:?}, written {:?}",
                    claude_import_line(text),
                    claude.map(|out| out.contains("@notes/today.md"))
                ));
            }
        }
        assert!(missed.is_empty(), "imports not refused: {missed:#?}");
    }

    #[test]
    fn a_character_a_diff_would_not_show_is_refused() {
        for text in [
            "a\u{202E}b",
            "a\u{E0041}b",
            "a\u{0007}b",
            "a\rb",
            "a\u{200B}b",
        ] {
            assert!(hidden_characters(text).is_err(), "{text:?}");
        }
        for text in ["tab\there", "emoji \u{1F468}\u{200D}\u{1F4BB}", "åäö"] {
            assert!(hidden_characters(text).is_ok(), "{text:?}");
        }
        // Default-ignorables the routing reader refuses (is_invisible_in_routing) show as nothing too.
        let missed: Vec<&str> = ["a\u{E0100}b", "a\u{FE0F}b", "\u{3164}", "a\u{034F}b"]
            .into_iter()
            .filter(|text| hidden_characters(text).is_ok())
            .collect();
        assert!(missed.is_empty(), "hidden characters allowed: {missed:?}");
        // A presentation selector right after a visible non-ASCII character is part of an emoji.
        for text in [
            "love \u{2764}\u{FE0F}",
            "text \u{2764}\u{FE0E}",
            "eye \u{1F441}\u{FE0F}\u{200D}\u{1F5E8}\u{FE0F}",
        ] {
            assert!(hidden_characters(text).is_ok(), "{text:?}");
        }
        // Anywhere else it shows as nothing: after ASCII, at a start, after a joiner or a selector.
        for text in [
            "a\u{FE0E}b",
            "1\u{FE0F}\u{20E3}",
            " \u{FE0F}",
            "\u{FE0F}",
            "x\n\u{FE0F}",
            "a\u{200D}\u{FE0F}",
            "\u{2764}\u{FE0F}\u{FE0E}\u{FE0F}",
            "\u{2764}\u{FE00}",
            "\u{00A0}\u{FE0F}",
            "\u{3000}\u{FE0F}",
        ] {
            assert!(hidden_characters(text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn the_source_file_never_gets_the_section_and_an_unreadable_source_fails_the_others() {
        let mut broken = own("x");
        broken.text = Err("~/.claude/CLAUDE.md is a link; links are not followed".to_string());
        assert_eq!(
            compose_for(
                Some(&ArtifactId::ClaudeRules),
                "# Base\n".into(),
                Some(&broken)
            )
            .expect("source"),
            "# Base\n"
        );
        assert!(compose_for(
            Some(&ArtifactId::CodexRules),
            "# Base\n".into(),
            Some(&broken)
        )
        .is_err());
        assert!(compose_for(None, "# Base\n".into(), Some(&broken)).is_err());
    }
}
