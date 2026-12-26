//! Explicit, bounded project inspection. No config, imports, subprocesses or mutations.
//! Only relative names, sizes and line references cross the IPC boundary.
use super::skill_import::{resolve_root, source_path, SourceDir};
use crate::artifact_registry::SkillName;
use crate::rules_block::Fence;
use serde::Serialize;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::Path;

const RULE_FILES: &[&str] = &[
    "AGENTS.override.md",
    "AGENTS.md",
    "CLAUDE.md",
    "CLAUDE.local.md",
    ".claude/CLAUDE.md",
    ".claude/AGENTS.md",
    "GEMINI.md",
    ".agents/AGENTS.md",
    ".agents/GEMINI.md",
];
const SKILL_DIRS: &[&str] = &[".agents/skills", ".claude/skills", ".opencode/skills"];
const RULE_DIRS: &[&str] = &[".agents/rules", ".agent/rules", ".claude/rules"];
const FILE_LIMIT: u64 = 128 * 1024;
const MAX_ENTRIES: usize = 128;
const MAX_MATCHES: usize = 12;
const MAX_DEPTH: usize = 16;
const MAX_SCAN_ENTRIES: usize = 1024;
const SCAN_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Default, Serialize)]
pub struct ProjectHealth {
    folders: Vec<String>,
    rules: Vec<RuleFile>,
    skills: Vec<ProjectSkill>,
    matches: Vec<RuleMatch>,
    more_matches: bool,
    skipped: Vec<String>,
}

#[derive(Serialize)]
struct RuleFile {
    path: String,
    bytes: usize,
    characters: usize,
    lines: usize,
    imports_agents: bool,
    nonempty: bool,
}

#[derive(Serialize)]
struct ProjectSkill {
    path: String,
    name: String,
    characters: usize,
}

#[derive(Serialize)]
struct RuleMatch {
    left_path: String,
    right_path: String,
    left: usize,
    right: usize,
    opposite: bool,
}

#[tauri::command(async)]
pub fn get_project_health(
    path: String,
    working_dir: Option<String>,
) -> Result<ProjectHealth, String> {
    let home = crate::agent_targets::home_dir().map_err(|_| "Home folder unavailable.")?;
    inspect(&path, &home, working_dir.as_deref().unwrap_or_default())
}

fn inspect(raw: &str, home: &Path, working_dir: &str) -> Result<ProjectHealth, String> {
    if raw.len() > 4096 || raw.trim() != raw || raw.chars().any(char::is_control) {
        return Err("Check the folder path for extra whitespace or control characters.".into());
    }
    // A rooted suffix would replace the home directory in Path::join.
    if raw.strip_prefix("~/").is_some_and(|suffix| {
        matches!(
            Path::new(suffix).components().next(),
            Some(std::path::Component::RootDir | std::path::Component::Prefix(_))
        )
    }) {
        return Err("Use a relative folder name after ~/.".into());
    }
    let path = source_path(raw, home)
        .map_err(|_| "Enter a full folder path or a path starting with ~/.")?;
    if path
        .components()
        .any(|c| c == std::path::Component::ParentDir)
    {
        return Err("Use a folder path without parent traversals.".into());
    }
    let path = resolve_root(&path).map_err(|_| "Choose a readable project folder.")?;
    let root = SourceDir::inspect(&path)
        .map_err(|_| "Choose a readable folder. Linked project folders are skipped.")?;
    if root
        .same_folder(home)
        .map_err(|_| "Cannot verify the project folder.")?
    {
        return Err("Choose a project folder, not the home folder.".into());
    }
    // Validate the entire chain before reading any rule or skill. Never infer a
    // repository root from an ancestor, a .git file or a path supplied by a rule.
    let mut levels = vec![(String::new(), root)];
    if !working_dir.is_empty() {
        let invalid = "Choose a readable subfolder inside the project.";
        if working_dir.len() > 512 || working_dir.split('/').count() > MAX_DEPTH {
            return Err(invalid.into());
        }
        for part in working_dir.split('/') {
            if part.is_empty()
                || part.trim() != part
                || part.ends_with('.')
                || part.eq_ignore_ascii_case(".git")
                || part.len() > 128
                || part.contains(['\\', ':', '\u{2028}', '\u{2029}'])
                || part
                    .chars()
                    .any(|c| c.is_control() || crate::skill_discovery::hides_or_reorders_text(c))
            {
                return Err(invalid.into());
            }
            let (folder, parent) = levels.last().unwrap();
            let next = parent.child_dir(part).map_err(|_| invalid)?;
            if next.same_folder(home).map_err(|_| invalid)? {
                return Err(invalid.into());
            }
            levels.push((relative(folder, part), next));
        }
    }

    let mut result = ProjectHealth::default();
    let mut budget = SCAN_LIMIT;
    let mut entries = MAX_SCAN_ENTRIES;
    let mut index = BTreeMap::new();
    for (folder, root) in levels {
        for &path in RULE_FILES {
            let full = relative(&folder, path);
            // A working folder such as .claude may also be a source of its parent.
            if result.rules.iter().any(|rule| rule.path == full) {
                continue;
            }
            if let Some(text) = result.read(&root, path, &full, &mut budget) {
                result.add_rule(full, &text, &mut index);
            }
        }
        result.scan_dirs(&root, &folder, &mut budget, &mut entries, &mut index);
        result.folders.push(folder);
    }
    result.skipped.sort();
    result.skipped.dedup();
    Ok(result)
}

fn relative(folder: &str, path: &str) -> String {
    if folder.is_empty() {
        path.to_string()
    } else {
        format!("{folder}/{path}")
    }
}

// A reference to the most recent earlier file with each instruction and polarity.
// Instruction text stays in this temporary index, never in the response.
type RuleIndex = BTreeMap<(String, bool), (usize, usize)>;

impl ProjectHealth {
    fn scan_dirs(
        &mut self,
        root: &SourceDir,
        folder: &str,
        budget: &mut u64,
        entries: &mut usize,
        index: &mut RuleIndex,
    ) {
        for &base in RULE_DIRS.iter().chain(SKILL_DIRS) {
            let base_path = relative(folder, base);
            let dir = match child(root, base) {
                Ok(dir) => dir,
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                Err(_) => {
                    self.skipped.push(base_path);
                    continue;
                }
            };
            let Ok(mut names) = dir.names(MAX_ENTRIES.min(*entries) + 1) else {
                self.skipped.push(base_path);
                continue;
            };
            if names.len() > MAX_ENTRIES.min(*entries) {
                self.skipped.push(base_path);
                continue;
            }
            *entries -= names.len();
            names.sort();
            for entry in names {
                let Some(name) = entry.to_str() else {
                    self.skipped.push(base_path.clone());
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                if name.len() > 128
                    || name
                        .chars()
                        .any(crate::skill_discovery::hides_or_reorders_text)
                    || name
                        .chars()
                        .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
                    || name.contains(['\\', ':'])
                {
                    self.skipped.push(base_path.clone());
                    continue;
                }
                if RULE_DIRS.contains(&base) {
                    if name.ends_with(".md") {
                        let path = format!("{base_path}/{name}");
                        if let Some(text) = self.read(&dir, name, &path, budget) {
                            self.add_rule(path, &text, index);
                        }
                    }
                } else {
                    let folder = match dir.child_dir(name) {
                        Ok(folder) => folder,
                        Err(e)
                            if matches!(
                                e.kind(),
                                ErrorKind::NotFound | ErrorKind::NotADirectory
                            ) =>
                        {
                            continue
                        }
                        Err(_) => {
                            self.skipped.push(format!("{base_path}/{name}"));
                            continue;
                        }
                    };
                    let relative = format!("{base_path}/{name}/SKILL.md");
                    if let Some(text) = self.read(&folder, "SKILL.md", &relative, budget) {
                        let Ok(fields) = crate::skill_discovery::frontmatter_fields(&text) else {
                            self.skipped.push(relative);
                            continue;
                        };
                        let id = fields.get("name").map(String::as_str).unwrap_or(name);
                        if id.len() > 128 || SkillName::new(id).is_none() {
                            self.skipped.push(relative);
                            continue;
                        }
                        let characters = id.chars().count()
                            + fields.get("description").map_or(0, |v| v.chars().count());
                        self.skills.push(ProjectSkill {
                            path: relative,
                            name: id.into(),
                            characters,
                        });
                    }
                }
            }
        }
    }
}

fn child(root: &SourceDir, path: &str) -> std::io::Result<SourceDir> {
    let mut parts = path.split('/');
    let mut dir = root.child_dir(parts.next().unwrap())?;
    for part in parts {
        dir = dir.child_dir(part)?;
    }
    Ok(dir)
}

impl ProjectHealth {
    fn read(
        &mut self,
        root: &SourceDir,
        path: &str,
        relative: &str,
        budget: &mut u64,
    ) -> Option<String> {
        let cap = FILE_LIMIT.min(*budget);
        let result = match path.rsplit_once('/') {
            Some((parent, file)) => {
                child(root, parent).and_then(|d| d.read_text(file, cap, budget))
            }
            None => root.read_text(path, cap, budget),
        };
        match result {
            Ok(text) => Some(text),
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(_) => {
                self.skipped.push(relative.into());
                None
            }
        }
    }

    fn add_rule(&mut self, path: String, text: &str, index: &mut RuleIndex) {
        let file = self.rules.len();
        if !self.more_matches {
            let mut here = BTreeMap::new();
            for (right, key, negative) in instructions(text) {
                let opposite = index.get(&(key.clone(), !negative));
                let instruction = (key, negative);
                if let Some(&(earlier, left)) = opposite.or_else(|| index.get(&instruction)) {
                    if self.matches.len() == MAX_MATCHES {
                        self.more_matches = true;
                        break;
                    }
                    self.matches.push(RuleMatch {
                        left_path: self.rules[earlier].path.clone(),
                        right_path: path.clone(),
                        left,
                        right,
                        opposite: opposite.is_some(),
                    });
                }
                here.entry(instruction).or_insert((file, right));
            }
            index.extend(here);
        }
        self.rules.push(RuleFile {
            bytes: text.len(),
            characters: text.chars().count(),
            lines: text.lines().count(),
            nonempty: !text.trim().is_empty(),
            imports_agents: Path::new(&path)
                .file_name()
                .is_some_and(|n| n == "CLAUDE.md")
                && prose(text)
                    .any(|(_, line)| matches!(line.trim_end(), "@AGENTS.md" | "@./AGENTS.md")),
            path,
        });
    }
}

fn prose(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut fence: Option<Fence> = None;
    let mut comment = false;
    text.lines().enumerate().filter_map(move |(n, raw)| {
        if let Some(marker) = &fence {
            if marker.closed_by(raw) {
                fence = None;
            }
            return None;
        }
        if !comment {
            fence = Fence::opened_by(raw);
            if fence.is_some() {
                return None;
            }
        }
        if comment || raw.contains("<!--") {
            for part in raw.split_inclusive("-->") {
                if part.contains("<!--") {
                    comment = true;
                }
                if part.ends_with("-->") {
                    comment = false;
                }
            }
            return None;
        }
        Some((n, raw))
    })
}

// Only compare short standalone imperatives, preserving case in their arguments.
fn instructions(text: &str) -> impl Iterator<Item = (usize, String, bool)> + '_ {
    let mut example = None;
    let mut qualified = false;
    prose(text).filter_map(move |(n, raw)| {
        let line = raw.trim();
        if line.starts_with('#') {
            let level = line.chars().take_while(|c| *c == '#').count();
            if example.is_none_or(|depth| level <= depth) {
                example = line
                    .to_ascii_lowercase()
                    .contains("example")
                    .then_some(level);
            }
            qualified = false;
            return None;
        }
        if line.is_empty() {
            qualified = false;
            return None;
        }
        if line.ends_with([':', ',', ';']) {
            qualified = true;
        }
        if qualified
            || example.is_some()
            || raw.starts_with([' ', '\t'])
            || line.len() > 300
            || line.contains(['<', '>', '|', ':', ';', '!', '?', '`'])
            || line.contains(". ")
        {
            return None;
        }
        let line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        let (verb, rest) = line.split_once(' ')?;
        let do_not = line.to_ascii_lowercase().starts_with("do not ");
        let negative = verb.eq_ignore_ascii_case("never") || do_not;
        let action = if do_not {
            &line[7..]
        } else if negative || verb.eq_ignore_ascii_case("always") {
            rest
        } else {
            line
        };
        let (verb, args) = action.trim_end_matches('.').split_once(' ')?;
        let verb = verb.to_ascii_lowercase();
        if !matches!(
            verb.as_str(),
            "use"
                | "run"
                | "check"
                | "read"
                | "ask"
                | "keep"
                | "test"
                | "commit"
                | "write"
                | "push"
                | "prefer"
                | "avoid"
                | "require"
                | "add"
                | "edit"
                | "verify"
                | "deploy"
                | "include"
                | "answer"
                | "reply"
        ) || args.trim().is_empty()
            || args.split_whitespace().any(|word| {
                matches!(
                    word.to_ascii_lowercase().as_str(),
                    "if" | "when" | "unless" | "except" | "not" | "never" | "only"
                )
            })
        {
            return None;
        }
        Some((n + 1, format!("{verb} {args}"), negative))
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };
    struct Folder(PathBuf);
    impl Folder {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = std::env::temp_dir().join(format!("riggverk-project-{stamp}"));
            fs::create_dir_all(root.join("repo")).unwrap();
            Self(root)
        }
        fn write(&self, path: &str, content: impl AsRef<[u8]>) {
            let file = self.0.join("repo").join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
        fn read(&self) -> ProjectHealth {
            inspect("~/repo", &self.0, "").unwrap()
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn only_metadata_and_references_leave_the_selected_root() {
        let f = Folder::new();
        f.write("AGENTS.md", "Use tabs.\nRun tests.\nPrivate example text.");
        f.write(
            "CLAUDE.md",
            "@AGENTS.md\n\nNever use tabs.\nRun tests.\n~~~\nRun tests.\n~~~",
        );
        f.write(".claude/rules/guide.md", "Use spaces.");
        f.write("nested/AGENTS.md", "Unknown.");
        f.write(
            ".agents/skills/diagnose/SKILL.md",
            "---\nname: diagnose\ndescription: Check files\n---\nprivate body",
        );
        let s = f.read();
        assert_eq!(s.rules.len(), 3);
        assert!(s.rules[1].imports_agents);
        assert_eq!(s.matches.len(), 2);
        assert_eq!(
            (s.matches[0].left, s.matches[0].right, s.matches[0].opposite),
            (1, 3, true)
        );
        assert!(!s.matches[1].opposite);
        assert_eq!(s.skills.len(), 1);
        assert_eq!(s.skills[0].characters, 19);
        let wire = serde_json::to_string(&s).unwrap();
        for omitted in [
            "Private example",
            "Run tests",
            "private body",
            "Check files",
            "nested/",
            f.0.to_str().unwrap(),
        ] {
            assert!(!wire.contains(omitted));
        }
    }

    #[test]
    fn follows_only_the_selected_chain_and_reports_cross_level_lines() {
        let f = Folder::new();
        f.write("AGENTS.md", "Use tabs.\nRun tests.");
        f.write("apps/CLAUDE.md", "Run tests.");
        f.write("apps/web/AGENTS.override.md", "\nNever use tabs.");
        f.write("apps/web/AGENTS.md", "  \n");
        f.write("apps/api/AGENTS.md", "Sibling.");
        f.write("apps/web/deeper/CLAUDE.md", "Descendant.");
        f.write(
            "apps/web/.agents/skills/x/SKILL.md",
            "---\nname: x\n---\nPrivate body",
        );
        let result = inspect("~/repo", &f.0, "apps/web").unwrap();
        assert_eq!(result.folders, ["", "apps", "apps/web"]);
        assert_eq!(result.rules.len(), 4);
        assert!(!result.rules[3].nonempty);
        assert_eq!(result.skills[0].path, "apps/web/.agents/skills/x/SKILL.md");
        assert_eq!(result.matches.len(), 2);
        let hit = &result.matches[1];
        assert_eq!(hit.left_path, "AGENTS.md");
        assert_eq!(hit.right_path, "apps/web/AGENTS.override.md");
        assert_eq!((hit.left, hit.right, hit.opposite), (1, 2, true));
        let wire = serde_json::to_string(&result).unwrap();
        assert!(!wire.contains("Private body") && !wire.contains("tabs"));
    }

    #[test]
    fn a_rule_at_two_discovery_locations_does_not_match_itself() {
        let f = Folder::new();
        f.write(".claude/CLAUDE.md", "Run tests.");
        let result = inspect("~/repo", &f.0, ".claude").unwrap();
        assert_eq!(result.rules.len(), 1);
        assert!(result.matches.is_empty());
    }

    #[test]
    fn rejects_ambiguous_or_unbounded_working_directories() {
        let f = Folder::new();
        f.write("apps/web/AGENTS.md", "Use tabs.");
        for dir in [
            "/apps",
            "apps/../apps",
            "apps/.",
            "apps//web",
            "apps/",
            "apps\\web",
            "C:/apps",
            ".git",
            "apps\n",
            " apps",
            "missing",
        ] {
            assert!(inspect("~/repo", &f.0, dir).is_err(), "{dir:?}");
        }
        let deep = vec!["a"; MAX_DEPTH + 1].join("/");
        f.write(&format!("{deep}/AGENTS.md"), "Use tabs.");
        assert!(inspect("~/repo", &f.0, &deep).is_err());
        let root = f.0.join("repo");
        assert!(inspect(root.to_str().unwrap(), &root.join("apps"), "apps/web").is_err());
    }

    #[test]
    fn all_levels_share_the_byte_budget() {
        let f = Folder::new();
        for dir in ["", "sub/"] {
            for name in RULE_FILES {
                f.write(&format!("{dir}{name}"), vec![b'x'; FILE_LIMIT as usize]);
            }
        }
        let result = inspect("~/repo", &f.0, "sub").unwrap();
        assert_eq!(result.rules.len() as u64 * FILE_LIMIT, SCAN_LIMIT);
        assert_eq!(result.skipped.len(), 2);
        assert!(result.skipped.iter().all(|s| s.starts_with("sub/")));
    }

    #[test]
    fn home_relative_input_cannot_replace_the_home_prefix() {
        let f = Folder::new();
        let other_home = f.0.join("other");
        fs::create_dir(&other_home).unwrap();
        let path = f.0.join("repo");
        assert!(inspect(path.to_str().unwrap(), &other_home, "").is_ok());
        assert!(inspect(&format!("~/{}", path.display()), &other_home, "").is_err());
    }

    #[test]
    fn skipped_entries_keep_their_project_relative_path() {
        let f = Folder::new();
        f.write("AGENTS.md", "Run tests.");
        f.write(".agents/skills/README.md", "No skill here.");
        f.write(
            ".claude/rules/AGENTS.md",
            vec![b'x'; FILE_LIMIT as usize + 1],
        );
        f.write(".agents/skills/check/SKILL.md", [0xff]);
        f.write(".claude/skills/check/SKILL.md", [0xff]);
        let s = f.read();
        assert_eq!(s.rules[0].path, "AGENTS.md");
        assert_eq!(
            s.skipped,
            [
                ".agents/skills/check/SKILL.md",
                ".claude/rules/AGENTS.md",
                ".claude/skills/check/SKILL.md",
            ]
        );
    }

    #[test]
    fn refuses_unsafe_roots_and_marks_incomplete_data() {
        let f = Folder::new();
        for path in ["~", "repo", "~/repo/../repo", "~/missing"] {
            assert!(inspect(path, &f.0, "").is_err());
        }
        f.write("CLAUDE.md", vec![b'x'; FILE_LIMIT as usize + 1]);
        f.write("AGENTS.md", [0xff]);
        f.write(
            ".claude/skills/demo/SKILL.md",
            "---\nname: a\nname: b\n---\n",
        );
        let s = f.read();
        assert!(s.rules.is_empty() && s.skills.is_empty());
        assert_eq!(s.skipped.len(), 3);
    }

    #[test]
    fn line_checks_ignore_conditional_instructions_and_bound_matches() {
        let f = Folder::new();
        f.write("AGENTS.md", "Do not:\n- run tests.\n\nUse tabs.");
        f.write(
            "CLAUDE.md",
            format!("Run tests.\n{}", "Use tabs.\n".repeat(25)),
        );
        let s = f.read();
        assert!(s.more_matches);
        assert_eq!(s.matches.len(), MAX_MATCHES);
        assert_eq!(s.matches[0].right, 2);
    }

    #[test]
    fn examples_and_comments_do_not_count_as_imports() {
        let f = Folder::new();
        f.write("CLAUDE.md", "~~~\n@AGENTS.md\n~~~\n<!--\n@AGENTS.md\n-->\n");
        assert!(!f.read().rules[0].imports_agents);
    }

    #[test]
    fn invalid_text_still_counts_toward_the_read_limit() {
        let f = Folder::new();
        f.write("CLAUDE.md", [0xff, 0xff]);
        f.write("AGENTS.md", "ok");
        let dir = SourceDir::inspect(&f.0.join("repo")).unwrap();
        let mut budget = 3;
        assert!(dir.read_text("CLAUDE.md", FILE_LIMIT, &mut budget).is_err());
        assert_eq!(budget, 1);
        assert!(dir.read_text("AGENTS.md", FILE_LIMIT, &mut budget).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_including_skill_folder_and_file_aliases() {
        use std::os::unix::fs::symlink;
        let f = Folder::new();
        f.write("source", "Run tests.");
        let repo = f.0.join("repo");
        symlink(&repo, f.0.join("alias")).unwrap();
        assert!(inspect("~/alias", &f.0, "").is_err());
        symlink(&f.0, repo.join("escape")).unwrap();
        assert!(inspect("~/repo", &f.0, "escape/repo").is_err());
        symlink(repo.join("source"), repo.join("CLAUDE.md")).unwrap();
        fs::hard_link(repo.join("source"), repo.join("AGENTS.md")).unwrap();
        symlink(&repo, repo.join(".agents")).unwrap();
        let s = f.read();
        assert!(s.rules.is_empty() && s.skills.is_empty());
        assert!(s.skipped.contains(&"CLAUDE.md".to_string()));
        assert!(s.skipped.contains(&".agents/skills".to_string()));
    }
}
