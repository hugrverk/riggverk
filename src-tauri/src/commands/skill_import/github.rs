//! Public repositories only. Resolve the ref once, then use immutable Git objects.
//! Never clone, execute repository code or follow URLs from API responses.
use super::*;

const URL_ERROR: &str = "Use https://github.com/owner/repo or a public /tree/ref/folder URL without credentials, parameters or fragments.";
const TREE_ERROR: &str =
    "GitHub returned an incomplete or unsupported file tree. Choose a smaller repository.";
const BUDGET_ERROR: &str =
    "Select a smaller skill folder. One preview supports 40 files and 8 MiB total.";
const MAX_FILES: usize = 40;
const MAX_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug)]
struct Repo {
    slug: String,
    revision: String,
    directory: String,
}

fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 100
        && !s.starts_with('.')
        && !s.contains("..")
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
}

fn oid(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|c| c.is_ascii_hexdigit())
}

impl Repo {
    fn parse(url: &str) -> Result<Self, String> {
        if url.len() > 600 {
            return Err(URL_ERROR.into());
        }
        let path = url.strip_prefix("https://github.com/").ok_or(URL_ERROR)?;
        let parts: Vec<_> = path.strip_suffix('/').unwrap_or(path).split('/').collect();
        if !(2..=12).contains(&parts.len()) || !parts.iter().all(|part| segment(part)) {
            return Err(URL_ERROR.into());
        }
        let owner = parts[0];
        let repo = parts[1].strip_suffix(".git").unwrap_or(parts[1]);
        if owner.len() > 39
            || !owner
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
            || !segment(repo)
        {
            return Err(URL_ERROR.into());
        }
        let (revision, folder) = match &parts[2..] {
            [] => ("HEAD", &[][..]),
            ["tree", rev, rest @ ..] => (*rev, rest),
            ["blob", rev, rest @ .., "SKILL.md"] => (*rev, rest),
            _ => return Err(URL_ERROR.into()),
        };
        Ok(Self {
            slug: format!("{owner}/{repo}"),
            revision: revision.into(),
            directory: folder.join("/"),
        })
    }

    fn validate_commit(&self, commit: &Commit) -> Result<(), String> {
        if !oid(&commit.sha)
            || !oid(&commit.commit.tree.sha)
            || (oid(&self.revision) && !self.revision.eq_ignore_ascii_case(&commit.sha))
            || !format!("https://github.com/{}/commit/{}", self.slug, commit.sha)
                .eq_ignore_ascii_case(&commit.html_url)
        {
            return Err("GitHub did not confirm the requested repository and commit.".into());
        }
        Ok(())
    }
}

#[derive(Deserialize)]
struct Commit {
    sha: String,
    html_url: String,
    commit: CommitObject,
}
#[derive(Deserialize)]
struct CommitObject {
    tree: TreeId,
}
#[derive(Deserialize)]
struct TreeId {
    sha: String,
}
#[derive(Deserialize)]
struct Tree {
    sha: String,
    truncated: bool,
    tree: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    path: String,
    mode: String,
    #[serde(rename = "type")]
    kind: String,
    sha: String,
    size: Option<u64>,
}

struct Skill<'a> {
    prefix: String,
    files: Vec<(&'a str, &'a Entry)>,
    omitted: BTreeSet<String>,
}

// Validate all paths and limits before requesting any blobs.
fn plan<'a>(repo: &Repo, commit: &Commit, tree: &'a Tree) -> Result<Vec<Skill<'a>>, String> {
    repo.validate_commit(commit)?;
    if tree.truncated || tree.sha != commit.commit.tree.sha || tree.tree.len() > 20_000 {
        return Err(TREE_ERROR.into());
    }
    let root = if repo.directory.is_empty() {
        String::new()
    } else {
        format!("{}/", repo.directory)
    };
    let mut prefixes = BTreeSet::new();
    for entry in &tree.tree {
        let Some(local) = entry.path.strip_prefix(&root) else {
            continue;
        };
        let Some(folder) = local.strip_suffix("SKILL.md") else {
            continue;
        };
        if !folder.is_empty() && !folder.ends_with('/') {
            continue;
        }
        let parts: Vec<_> = folder.trim_end_matches('/').split('/').collect();
        if folder.is_empty()
            || (parts.iter().all(|s| segment(s))
                && (parts.len() == 1 || (parts.len() == 2 && parts[0] == "skills")))
        {
            prefixes.insert(format!("{root}{folder}"));
        }
    }
    if prefixes.contains(&root) {
        prefixes.retain(|p| p == &root);
    }
    if prefixes.is_empty() {
        return Err("No SKILL.md found. Paste a GitHub URL for the skill folder.".into());
    }
    if prefixes.len() > MAX_FILES {
        return Err(BUDGET_ERROR.into());
    }
    let mut total = 0;
    let mut count = 0;
    let mut skills = Vec::new();
    for prefix in prefixes {
        let mut files = Vec::new();
        let mut names = BTreeSet::new();
        let mut omitted = BTreeSet::new();
        let mut support = 0;
        for entry in &tree.tree {
            let Some(rel) = entry.path.strip_prefix(&prefix) else {
                continue;
            };
            if rel.len() > 420
                || rel.split('/').any(|p| matches!(p, "" | "." | ".."))
                || !names.insert(rel.to_ascii_lowercase())
                || names.len() > MAX_SKILL_ENTRIES
            {
                return Err(TREE_ERROR.into());
            }
            if !matches!(
                (entry.kind.as_str(), entry.mode.as_str()),
                ("tree", "040000") | ("blob", "100644" | "100755")
            ) {
                return Err("Links, submodules and special files cannot be imported.".into());
            }
            if rel.split('/').any(|s| s.starts_with('.')) {
                omitted.insert(rel.into());
                continue;
            }
            if SkillRelPath::new(rel).is_none()
                || skill_security::private_path(rel)
                || !oid(&entry.sha)
                || (rel != "SKILL.md"
                    && rel
                        .rsplit('/')
                        .next()
                        .is_some_and(|s| s.eq_ignore_ascii_case("SKILL.md")))
            {
                return Err(
                    "Unsupported, nested or private file in the selected skill folder.".into(),
                );
            }
            if entry.kind == "tree" {
                continue;
            }
            let size = entry
                .size
                .filter(|n| *n <= MAX_SUPPORT_FILE_BYTES)
                .ok_or("A skill file exceeds 1 MiB or has no size.")?;
            count += 1;
            total += size;
            if rel != "SKILL.md" {
                support += size;
            }
            if total > MAX_BYTES || count > MAX_FILES || support > MAX_SUPPORT_TOTAL_BYTES {
                return Err(BUDGET_ERROR.into());
            }
            files.push((rel, entry));
        }
        if !files.iter().any(|(rel, _)| *rel == "SKILL.md") {
            return Err(TREE_ERROR.into());
        }
        skills.push(Skill {
            prefix,
            files,
            omitted,
        });
    }
    Ok(skills)
}

fn input(
    repo: &Repo,
    commit: &Commit,
    skill: &Skill<'_>,
    blobs: Vec<Vec<u8>>,
) -> Result<Input, String> {
    if blobs.len() != skill.files.len() {
        return Err(TREE_ERROR.into());
    }
    let mut scan = Scan {
        omitted: skill.omitted.iter().cloned().collect(),
        ..Default::default()
    };
    for ((rel, file), bytes) in skill.files.iter().zip(blobs) {
        if file.size != Some(bytes.len() as u64) {
            return Err("GitHub returned an incomplete file.".into());
        }
        add_file(
            &mut scan,
            rel,
            Origin::Download(bytes),
            &EntryMeta {
                kind: EntryKind::File,
                len: file.size.unwrap_or_default(),
                links: 1,
                executable: file.mode == "100755",
                identity: (0, 0),
            },
        );
    }
    let path = skill.prefix.trim_end_matches('/');
    let source = format!(
        "https://github.com/{}/tree/{}/{}",
        repo.slug, commit.sha, path
    );
    Ok(Input {
        kind: SourceKind::Github,
        source: source.trim_end_matches('/').into(),
        folder: if path.is_empty() {
            None
        } else {
            path.rsplit('/').next().map(str::to_owned)
        },
        scan,
    })
}

// The same validated Python 3.11+ runtime the app already uses for isolated helpers.
// The script is compiled into the binary. Repository data is never executable input.
fn get(path: &str, blob: bool, cap: usize, deadline: std::time::Instant) -> Result<String, String> {
    use crate::commands::process::{run_cmd_bounded, BoundedCmdOptions};
    let python = crate::commands::codex_runtime::codex_python()
        .ok_or("GitHub import needs a trusted Python 3.11 or later.")?;
    let time = deadline
        .checked_duration_since(std::time::Instant::now())
        .ok_or("GitHub import timed out.")?;
    let options = BoundedCmdOptions {
        timeout: Some(time.min(std::time::Duration::from_secs(16))),
        stdout_cap: if blob { cap * 2 + 1 } else { cap + 1 },
        stderr_cap: 1024,
        ..Default::default()
    };
    let result = run_cmd_bounded(
        python.to_str().ok_or("Unsupported Python location.")?,
        &[
            "-I",
            "-S",
            "-B",
            "-c",
            include_str!("github_read.py"),
            path,
            if blob { "blob" } else { "json" },
            &cap.to_string(),
        ],
        python.parent().ok_or("Unsupported Python location.")?,
        options,
    );
    if result.success {
        return Ok(result.stdout);
    }
    Err(match result.exit_code {
        Some(2)=>"Cannot read this public GitHub repository or revision. Check the URL.",
        Some(3)=>"GitHub refused this request or hit its anonymous rate limit. Retry later or use a local folder.",
        Some(4)=>TREE_ERROR,
        Some(5)=>"Downloaded bytes did not match the reviewed Git object.",
        _=>"Could not read GitHub over HTTPS. Check your connection or use a local folder.",
    }.into())
}

pub(super) fn download(url: &str) -> Result<Vec<Input>, String> {
    let repo = Repo::parse(url)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(90);
    let base = format!("/repos/{}", repo.slug);
    let commit: Commit = serde_json::from_str(&get(
        &format!("{base}/commits/{}", repo.revision),
        false,
        4 * 1024 * 1024,
        deadline,
    )?)
    .map_err(|_| "GitHub did not return a valid commit.")?;
    repo.validate_commit(&commit)?;
    let tree: Tree = serde_json::from_str(&get(
        &format!("{base}/git/trees/{}?recursive=1", commit.commit.tree.sha),
        false,
        6 * 1024 * 1024,
        deadline,
    )?)
    .map_err(|_| TREE_ERROR)?;
    let skills = plan(&repo, &commit, &tree)?;
    let mut inputs = Vec::new();
    for skill in skills {
        let mut blobs = Vec::new();
        for (_, file) in &skill.files {
            let size = file.size.ok_or(TREE_ERROR)? as usize;
            let data = get(
                &format!("{base}/git/blobs/{}", file.sha),
                true,
                size,
                deadline,
            )?;
            if data.len() != 2 * size || !data.is_ascii() {
                return Err(TREE_ERROR.into());
            }
            let bytes = (0..data.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&data[i..i + 2], 16).map_err(|_| TREE_ERROR))
                .collect::<Result<Vec<_>, _>>()?;
            blobs.push(bytes);
        }
        inputs.push(input(&repo, &commit, &skill, blobs)?);
    }
    Ok(inputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn commit() -> Commit {
        Commit {
            sha: "a".repeat(40),
            html_url: format!("https://github.com/example/tools/commit/{}", "a".repeat(40)),
            commit: CommitObject {
                tree: TreeId {
                    sha: "b".repeat(40),
                },
            },
        }
    }

    fn file(name: &str) -> Entry {
        Entry {
            path: format!("skills/demo/{name}"),
            mode: "100644".into(),
            kind: "blob".into(),
            sha: "c".repeat(40),
            size: Some(2),
        }
    }

    #[test]
    fn only_plain_github_urls_and_pinned_objects() {
        for url in [
            "http://github.com/a/b",
            "https://github.com.evil.test/a/b",
            "https://github.com/a/b?query",
            "https://github.com/a/b#fragment",
            "https://github.com/a/b/tree/main/../demo",
            "https://github.com/a/b/tree/main/%2e",
            "https://github.com/a/b/issues/1",
            "https://github.com/a@github.com/b",
        ] {
            assert!(Repo::parse(url).is_err());
        }
        let repo =
            Repo::parse("https://github.com/example/tools/blob/main/skills/demo/SKILL.md").unwrap();
        let commit = commit();
        let mut tree = Tree {
            sha: "b".repeat(40),
            truncated: false,
            tree: vec![file("SKILL.md"), file("scripts/a.sh")],
        };
        tree.tree[1].mode = "100755".into();
        let skills = plan(&repo, &commit, &tree).unwrap();
        let item = input(&repo, &commit, &skills[0], vec![vec![0; 2], vec![0; 2]]).unwrap();
        assert_eq!(
            item.source,
            format!(
                "https://github.com/example/tools/tree/{}/skills/demo",
                commit.sha
            )
        );
        assert!(item.scan.files[1].executable);
        tree.truncated = true;
        assert!(plan(&repo, &commit, &tree).is_err());
        tree.truncated = false;
        for path in [
            "../other",
            "Auth.json",
            "scripts/SKILL.md",
            "bad\\name",
            "a//b",
        ] {
            tree.tree[1] = file(path);
            assert!(plan(&repo, &commit, &tree).is_err());
        }
        tree.tree[1] = file("script");
        tree.tree[1].mode = "120000".into();
        assert!(plan(&repo, &commit, &tree).is_err());
        tree.tree[1] = file("script");
        tree.tree[1].size = Some(u64::MAX);
        assert!(plan(&repo, &commit, &tree).is_err());
        let pinned = Repo::parse(&format!(
            "https://github.com/example/tools/tree/{}",
            "c".repeat(40)
        ))
        .unwrap();
        assert!(pinned.validate_commit(&commit).is_err());
    }

    #[test]
    fn pinned_source_and_exact_bytes_reach_review_without_a_local_origin() {
        let temp = std::env::temp_dir().join(format!("rv-remote-{}", nonce().unwrap()));
        let root = temp.join("workspace");
        let repo = Repo::parse("https://github.com/example/tools").unwrap();
        let commit = commit();
        let data = b"---\nname: demo\ndescription: Preview only.\n---\n# Demo\n".to_vec();
        let mut entry = file("SKILL.md");
        entry.size = Some(data.len() as u64);
        let tree = Tree {
            sha: commit.commit.tree.sha.clone(),
            truncated: false,
            tree: vec![entry],
        };
        let skills = plan(&repo, &commit, &tree).unwrap();
        let remote = input(&repo, &commit, &skills[0], vec![data.clone()]).unwrap();
        let names = Names {
            bundled: Default::default(),
            other_packs: Default::default(),
        };
        fs::create_dir_all(&root).unwrap();
        let expected = remote.source.clone();
        let preview =
            stage_preview(root.clone(), temp.clone(), names, vec![remote], vec![]).unwrap();
        let stage = staging_root(&root).join(preview.token.unwrap());
        let manifest: Vec<StagedCandidate> =
            serde_json::from_slice(&fs::read(stage.join(MANIFEST_FILE)).unwrap()).unwrap();
        assert_eq!(manifest[0].source, expected);
        assert_eq!(manifest[0].kind, SourceKind::Github);
        assert_eq!(
            manifest[0].digest,
            tree_digest(&tree_files(&stage.join("0")).unwrap())
        );
        assert_eq!(fs::read(stage.join("0/SKILL.md")).unwrap(), data);
        assert!(!imported_skills_dir(&root).exists());
        let mut record = read_record(&root).unwrap();
        record.origins.push(RecordedOrigin {
            name: "demo".into(),
            source: "~/.agents/skills/demo".into(),
            kind: SourceKind::Folder,
        });
        record.origins.push(RecordedOrigin {
            name: "demo".into(),
            source: expected,
            kind: SourceKind::Github,
        });
        fs::create_dir_all(imported_pack_dir(&root)).unwrap();
        write_record(&root, &mut record).unwrap();
        assert_eq!(
            import_origins(&root).unwrap(),
            vec![(
                "~/.agents/skills/demo".to_string(),
                "demo".to_string(),
                false
            )]
        );
        fs::remove_dir_all(temp).unwrap();
    }
}
