//! On-demand inspection, independent of the lightweight startup SKILL.md scan.
use super::*;
use crate::{skill_loads::FolderPaths, skill_roots::ReadFolder};

#[derive(Default, Serialize)]
pub struct Inventory {
    copies: Vec<CopyReport>,
    skipped: usize,
}

#[derive(Serialize)]
struct CopyReport {
    path: String,
    findings: Vec<String>,
    blocked: bool,
    incomplete: bool,
    different: bool,
    matches_bundle: bool,
}

const MAX_COPIES: usize = 512;
const BYTE_BUDGET: u64 = 64 * 1024 * 1024;

pub(super) fn scan(
    home: &Path,
    folders: &FolderPaths,
    definitions: &crate::skill_definitions::Definitions,
) -> Inventory {
    let mut inventory = Inventory::default();
    let mut budget = BYTE_BUDGET;
    let mut visited = BTreeSet::new();
    let mut copies = BTreeMap::<(String, String), Vec<(usize, String)>>::new();
    for folder in ReadFolder::ALL {
        let Some(path) = folders.get(folder) else {
            inventory.skipped += 1;
            continue;
        };
        if !visited.insert(path) {
            continue;
        }
        let Ok(relative) = path.strip_prefix(home) else {
            inventory.skipped += 1;
            continue;
        };
        let open = || {
            let mut dir = SourceDir::inspect(home)?;
            for part in relative.components() {
                let std::path::Component::Normal(name) = part else {
                    return Err(std::io::ErrorKind::InvalidInput.into());
                };
                dir = dir.child_dir(name.to_str().ok_or(std::io::ErrorKind::InvalidData)?)?;
            }
            Ok::<_, std::io::Error>(dir)
        };
        let dir = match open() {
            Ok(dir) => dir,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                inventory.skipped += 1;
                continue;
            }
        };
        let mut roots = vec![(path.to_path_buf(), dir)];
        let extra = match folder {
            ReadFolder::DotCodex | ReadFolder::CodexHome => Some(".system"),
            ReadFolder::Claude => Some("synced"),
            _ => None,
        };
        if let Some(extra) = extra {
            match roots[0].1.child_dir(extra) {
                Ok(sub) => roots.push((path.join(extra), sub)),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => inventory.skipped += 1,
            }
        }
        let mut accounts = 0;
        while let Some((root, dir)) = roots.pop() {
            let Ok(mut names) = dir.names(MAX_FOLDER_ENTRIES + 1) else {
                inventory.skipped += 1;
                continue;
            };
            if names.len() > MAX_FOLDER_ENTRIES {
                inventory.skipped += 1;
                names.truncate(MAX_FOLDER_ENTRIES);
            }
            names.sort();
            for name in names {
                let Some(name) = name.to_str() else {
                    inventory.skipped += 1;
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                if inventory.copies.len() >= MAX_COPIES || budget == 0 {
                    inventory.skipped += 1;
                    break;
                }
                let child = match dir.child_dir(name) {
                    Ok(d) => d,
                    Err(e) if e.kind() == std::io::ErrorKind::NotADirectory => continue,
                    Err(_) => {
                        inventory.skipped += 1;
                        continue;
                    }
                };
                if let Err(e) = child.entry("SKILL.md") {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        inventory.skipped += 1;
                    } else if folder == ReadFolder::Claude && root == path.join("synced") {
                        // One optional account level. Only a local ordinal reaches the UI.
                        if accounts >= 32 {
                            inventory.skipped += 1;
                            continue;
                        }
                        accounts += 1;
                        roots.push((root.join(format!("[account {accounts}]")), child));
                    }
                    continue;
                }
                let path = root.join(name);
                let mut row = CopyReport {
                    path: crate::skill_loads::display_path(&path, home),
                    findings: Vec::new(),
                    blocked: false,
                    incomplete: false,
                    different: false,
                    matches_bundle: false,
                };
                let source = Found {
                    path,
                    kind: SourceKind::Folder,
                    at: Some(Location::new(child)),
                };
                if let Some((md, digest)) = assess(&source, &mut budget, &mut row, definitions) {
                    copies
                        .entry((name.to_owned(), md))
                        .or_default()
                        .push((inventory.copies.len(), digest));
                } else {
                    row.incomplete = true;
                }
                inventory.copies.push(row);
            }
        }
    }
    // Only compare against the shipping catalog, never a preferred pack or a
    // short SKILL.md fingerprint. Failure to read the bundle leaves findings visible.
    let bundled: BTreeMap<_, _> = crate::setup_roots::bundled_root()
        .ok()
        .and_then(|root| crate::skill_discovery::discover_skill_catalog(&root).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|skill| {
            let tree = tree_files(&skill.source_dir).ok()?;
            Some((skill.name, tree_digest(&tree)))
        })
        .collect();

    let mut names = BTreeMap::<&str, usize>::new();
    for (name, _) in copies.keys() {
        *names.entry(name).or_default() += 1;
    }
    for ((name, _), group) in &copies {
        if names[name.as_str()] > 1 {
            for (index, _) in group {
                inventory.copies[*index]
                    .findings
                    .push("Different SKILL.md under the same folder name".into());
            }
        }
        let different = group.windows(2).any(|pair| pair[0].1 != pair[1].1);
        for (index, digest) in group {
            let row = &mut inventory.copies[*index];
            row.different = different;
            row.matches_bundle = !row.blocked
                && !row.incomplete
                && !different
                && names[name.as_str()] == 1
                && bundled.get(name) == Some(digest);
        }
    }
    inventory
}

fn assess(
    source: &Found,
    budget: &mut u64,
    row: &mut CopyReport,
    definitions: &crate::skill_definitions::Definitions,
) -> Option<(String, String)> {
    let scan = scan_skill(source);
    if !scan.problems.is_empty() {
        return None;
    }
    row.incomplete = !scan.omitted.is_empty();
    let mut tree = SkillTree::default();
    let mut report = skill_security::Report::default();
    for file in scan.files {
        *budget = budget.checked_sub(file.size)?;
        let bytes = read_source(&file).ok()?;
        if report.check(&file.rel, &bytes, file.executable).is_err() {
            row.blocked = true;
            row.findings.push(skill_security::BLOCK.into());
        }
        if crate::skill_discovery::file_hides_or_reorders_text(&bytes) {
            row.blocked = true;
            row.findings.push("Hidden or reordered instructions".into());
        }
        if file.rel == "SKILL.md" {
            if let Ok(text) = std::str::from_utf8(&bytes) {
                if crate::skill_discovery::skill_fields(text).is_err() {
                    row.incomplete = true;
                }
                for key in crate::skill_discovery::privileged_keys(text) {
                    row.findings.push(format!("Agent behavior · {}", key.key));
                }
                if let Ok(Some(_)) = hidden_unicode(text) {
                    row.findings.push("Hidden Unicode".into());
                }
            } else {
                row.incomplete = true;
            }
        }
        if file.executable {
            tree.executables.insert(file.rel.clone());
        }
        tree.files.insert(file.rel, bytes);
    }
    if let Err(problem) = definitions.check_report(&report) {
        row.blocked = true;
        row.findings.push(problem);
    }
    row.findings.extend(report.notes());
    row.findings.sort();
    row.findings.dedup();
    Some((
        crate::stable_digest::bytes(tree.files.get("SKILL.md")?),
        tree_digest(&tree),
    ))
}
