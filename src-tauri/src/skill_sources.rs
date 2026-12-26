//! Where the skills of an install come from: the bundle and the user's skill packs.
//!
//! A pack is a folder of the user's own skills, `<workspace>/packs/<pack>/skills/<skill>/SKILL.md`
//! (one optional group level, as in the bundle). Packs add to the catalog, plus optional routing
//! lines for their own skills (`routing.md`, see [`crate::pack_routing`]) that the rules source
//! splices into the managed block; rules, agents and configs are otherwise read from the bundle. A skill is still identified by its root, name
//! and relative path, so ownership, backups and rollback work as for a bundled skill; only the
//! place its source is read from differs.
//!
//! - **Bundle wins.** A pack skill whose name the bundle ships is *shadowed*: listed, never
//!   installed. Two pack skills of one name are both an *error* (that skill only; the plan goes on).
//!   The one exception is the user's own choice for one name and one pack (see
//!   [`crate::preferred_pack_skills`]): that pack's skill is then in the catalog and the bundled
//!   skill of the name is not. It is decided here, once, so every reader of the catalog agrees.
//! - **Targets** are optional in a pack skill: without them it is for every harness.
//! - **Limits** are the bundle's (no symlinks, 64 files and 2 MiB per skill, four levels). On Unix
//!   a pack is refused as a whole when its folder, `skills/` or anything below `skills/` is group-
//!   or world-writable or not owned by the current user, and no pack is read when `packs/` itself
//!   is.
//! - **A missing pack is not a retirement.** After every successful transaction the installed pack
//!   skills are recorded in `.riggverk/pack-skills.json` (pack to skill names). A recorded name the
//!   catalog lacks is *held*: planned neither for update nor for removal until the user forgets the
//!   pack. A skill gone from a pack that is present was removed on purpose and is retired as usual.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::answer_style::AnswerStyle;
use crate::comment_policy::CommentPolicy;
use crate::decision_style::DecisionStyle;
use crate::pack_routing::PackRouting;
use crate::skill_discovery::DiscoveredSkill;

/// Folder of the packs inside the data folder. Never `skills/`: that path belongs to the cleanup
/// of the copies of the bundle that older releases kept in the data folder.
pub const PACKS_DIR: &str = "packs";
/// The app-owned pack that skill imports go into (see `commands::skill_import`). Only the app writes
/// it, so a skill gone from it was removed on purpose, even the last one.
pub const IMPORTED_PACK: &str = "imported";
/// File name inside the state folder (see `workspace_layout::state_file`).
pub const PACK_SKILLS_FILE: &str = "pack-skills.json";
const SCHEMA_VERSION: u32 = 1;
const MAX_FILE_BYTES: u64 = 512 * 1024;
pub(crate) const MAX_PACKS: usize = 64;
/// Entries one pack's `skills` tree may hold before it is read as hostile.
const MAX_TREE_ENTRIES: usize = 20_000;
const MAX_TREE_DEPTH: usize = 12;

/// The folder packs live in.
pub fn packs_dir(workspace_root: &Path) -> PathBuf {
    workspace_root.join(PACKS_DIR)
}

/// `[a-z0-9][a-z0-9-]{0,63}`.
pub fn valid_pack_name(name: &str) -> bool {
    let mut chars = name.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit())
        && name.len() <= 64
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

// ── Catalog ──

/// One skill of the merged catalog and the pack it comes from (`None`: the bundle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogSkill {
    pub(crate) security: crate::skill_security::Report,
    pub skill: DiscoveredSkill,
    pub pack: Option<String>,
}

/// What skill sources are read from. Production code passes a [`SkillSources`]; the plain paths
/// (the bundle alone) exist for tests only, so a production call site cannot silently ignore packs.
pub trait SourceRoot {
    /// The bundle: rules, agents, templates and configs are read from here only.
    fn bundle(&self) -> &Path;
    /// The merged catalog (bundle, then active pack skills).
    fn catalog(&self) -> Result<Vec<CatalogSkill>, String>;
    /// `SKILL.md` of the skill called `name`; the root-level bundle location when nothing holds it,
    /// which callers then find missing.
    fn skill_md(&self, name: &str) -> PathBuf;
    /// Directory of the skill called `name`, with the same fallback.
    fn skill_dir(&self, name: &str) -> PathBuf;
    /// The rendered routing section the packs add to the rules block (see
    /// [`crate::pack_routing`]); empty without packs, which leaves every rules source as bundled.
    fn pack_routing(&self) -> &str {
        ""
    }
    /// The skills the user disabled (see [`crate::disabled_skills`]): in the catalog, never
    /// installed. An error is the fixed phrase of a `disabled-skills.json` that cannot be used;
    /// whatever installs skills or renders routing then fails closed. None without a data folder.
    fn disabled(&self) -> Result<&BTreeSet<String>, &str> {
        Ok(&NO_DISABLED)
    }
    /// The folders imports were read from (see [`SkillSources::import_origins`]); none without a
    /// data folder.
    fn origins(&self) -> Result<&[(String, String, bool)], &str> {
        Ok(&[])
    }
    /// How much agents comment code (see [`crate::comment_policy`]): the section the rules block
    /// gets. An error is the fixed phrase of a `comment-policy.json` that cannot be used; whatever
    /// renders rules then fails closed. Harness default without a data folder.
    fn comment_policy(&self) -> Result<CommentPolicy, &str> {
        Ok(CommentPolicy::HarnessDefault)
    }
    /// How agents word their answers (see [`crate::answer_style`]): the section the rules block
    /// gets. An error is the fixed phrase of an `answer-style.json` that cannot be used; whatever
    /// renders rules then fails closed. Harness default without a data folder.
    fn answer_style(&self) -> Result<AnswerStyle, &str> {
        Ok(AnswerStyle::HarnessDefault)
    }
    /// How agents put the user's decisions (see [`crate::decision_style`]): the section the rules
    /// block gets. An error is the fixed phrase of a `decision-style.json` that cannot be used;
    /// whatever renders rules then fails closed. Harness default without a data folder.
    fn decision_style(&self) -> Result<DecisionStyle, &str> {
        Ok(DecisionStyle::HarnessDefault)
    }
    /// The user's own rules from one agent's rules file (see [`crate::own_rules`]): the section
    /// every other rules file gets. An error is the fixed phrase of an `own-rules.json` that cannot
    /// be used; whatever renders rules then fails closed. None without a data folder.
    fn own_rules(&self) -> Result<Option<&crate::own_rules::OwnRules>, &str> {
        Ok(None)
    }
}

static NO_DISABLED: BTreeSet<String> = BTreeSet::new();

/// The bundle alone. For code that reads an artifact which is no skill (rules, agents, configs,
/// templates); a skill read through it would miss the packs.
#[derive(Debug, Clone, Copy)]
pub struct BundleOnly<'a>(pub &'a Path);

impl SourceRoot for BundleOnly<'_> {
    fn bundle(&self) -> &Path {
        self.0
    }
    fn catalog(&self) -> Result<Vec<CatalogSkill>, String> {
        crate::skill_discovery::discover_skill_catalog(self.0)
            .map(|skills| {
                skills
                    .into_iter()
                    .map(|skill| CatalogSkill {
                        skill,
                        pack: None,
                        security: Default::default(),
                    })
                    .collect()
            })
            .map_err(|error| error.message().to_string())
    }
    fn skill_md(&self, name: &str) -> PathBuf {
        crate::skill_discovery::canonical_skill_md(self.0, name)
    }
    fn skill_dir(&self, name: &str) -> PathBuf {
        crate::skill_discovery::canonical_skill_dir(self.0, name)
    }
}

/// Plain paths are the bundle alone, in tests.
#[cfg(test)]
impl SourceRoot for Path {
    fn bundle(&self) -> &Path {
        self
    }
    fn catalog(&self) -> Result<Vec<CatalogSkill>, String> {
        BundleOnly(self).catalog()
    }
    fn skill_md(&self, name: &str) -> PathBuf {
        BundleOnly(self).skill_md(name)
    }
    fn skill_dir(&self, name: &str) -> PathBuf {
        BundleOnly(self).skill_dir(name)
    }
}

#[cfg(test)]
impl SourceRoot for PathBuf {
    fn bundle(&self) -> &Path {
        self.as_path()
    }
    fn catalog(&self) -> Result<Vec<CatalogSkill>, String> {
        BundleOnly(self.as_path()).catalog()
    }
    fn skill_md(&self, name: &str) -> PathBuf {
        BundleOnly(self.as_path()).skill_md(name)
    }
    fn skill_dir(&self, name: &str) -> PathBuf {
        BundleOnly(self.as_path()).skill_dir(name)
    }
}

/// State of one pack skill in the catalog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PackSkillState {
    /// In the catalog.
    Active,
    /// The bundle ships a skill of this name and wins.
    Shadowed,
    /// Not in the catalog: invalid, or its name is also another pack skill's.
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackSkillReport {
    pub(crate) security: crate::skill_security::Report,
    pub name: String,
    /// Name of the skill's directory, which may differ from `name`.
    pub folder: String,
    pub description: String,
    pub state: PackSkillState,
    /// Why the skill is not active; empty when it is.
    pub reason: String,
    /// `/`-separated path of the `SKILL.md` below the pack folder; empty for a skill that did not
    /// parse.
    pub relative_path: String,
    /// What the installer reads; `None` for a skill that did not parse.
    discovered: Option<DiscoveredSkill>,
    /// The bundle ships a skill of this name too. An active one replaces it by the user's choice;
    /// a shadowed one could.
    pub bundled_name: bool,
}

impl PackSkillReport {
    /// The `SKILL.md`, for a skill that parsed.
    pub fn skill_md_path(&self) -> Option<&Path> {
        self.discovered
            .as_ref()
            .map(|skill| skill.skill_md_path.as_path())
    }
}

/// One folder below `packs/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackReport {
    pub name: String,
    /// Set when the whole pack is refused: none of its skills is read.
    pub refused: Option<String>,
    pub skills: Vec<PackSkillReport>,
    /// Its `routing.md`; [`PackRouting::None`] for a refused pack, which is not read.
    pub routing: PackRouting,
}

/// A recorded pack skill the catalog lacks. It is kept as it is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldSkill {
    pub pack: String,
    pub name: String,
    /// `Missing`: the pack folder is gone or refused. `Error`: the skill is in the pack and broken.
    pub state: HeldState,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HeldState {
    Missing,
    Error,
}

/// The bundle and the packs of one data folder, read once.
#[derive(Debug, Clone)]
pub struct SkillSources {
    pub(crate) definitions: Result<crate::skill_definitions::Definitions, String>,
    bundled: PathBuf,
    workspace_root: PathBuf,
    catalog: Result<Vec<CatalogSkill>, String>,
    by_name: HashMap<String, usize>,
    packs: Vec<PackReport>,
    /// Problems with entries of `packs/` that are no pack (a bad name, a link).
    ignored: Vec<(String, String)>,
    held: Vec<HeldSkill>,
    /// Why `pack-skills.json` cannot be used, when it exists and cannot.
    record_problem: Option<String>,
    /// The routing section of the packs, rendered once (see [`crate::pack_routing`]).
    routing_section: String,
    /// `disabled-skills.json` (see [`crate::disabled_skills`]).
    disabled: Result<BTreeSet<String>, String>,
    /// Bundled skill names that are out of the catalog by the user's choice, each with the pack
    /// whose skill stands in: active, or held while that pack cannot be read.
    replaced: BTreeMap<String, String>,
    /// Every stored choice, also one that changes nothing now (its pack is away and nothing of
    /// it is installed). Empty while the choice file cannot be used.
    choices: BTreeMap<String, String>,
    /// The folders imports were read from, with the name each was imported as and whether it is
    /// released, as the import record shows them (see [`crate::commands::import_origins`]); Err while the record cannot
    /// be used.
    import_origins: Result<Vec<(String, String, bool)>, String>,
    /// `comment-policy.json` (see [`crate::comment_policy`]).
    comment_policy: Result<CommentPolicy, String>,
    /// `answer-style.json` (see [`crate::answer_style`]).
    answer_style: Result<AnswerStyle, String>,
    /// `decision-style.json` (see [`crate::decision_style`]).
    decision_style: Result<DecisionStyle, String>,
    /// `own-rules.json` and the user's own text in the chosen source file, read once (see
    /// [`crate::own_rules`]).
    own_rules: Result<Option<crate::own_rules::OwnRules>, String>,
}

impl SourceRoot for SkillSources {
    fn bundle(&self) -> &Path {
        &self.bundled
    }
    fn catalog(&self) -> Result<Vec<CatalogSkill>, String> {
        self.catalog.clone()
    }
    fn skill_md(&self, name: &str) -> PathBuf {
        self.find(name)
            .map(|skill| skill.skill.skill_md_path.clone())
            .unwrap_or_else(|| self.bundled.join("skills").join(name).join("SKILL.md"))
    }
    fn skill_dir(&self, name: &str) -> PathBuf {
        self.find(name)
            .map(|skill| skill.skill.source_dir.clone())
            .unwrap_or_else(|| self.bundled.join("skills").join(name))
    }
    fn pack_routing(&self) -> &str {
        &self.routing_section
    }
    fn disabled(&self) -> Result<&BTreeSet<String>, &str> {
        self.disabled.as_ref().map_err(String::as_str)
    }
    fn origins(&self) -> Result<&[(String, String, bool)], &str> {
        self.import_origins()
    }
    fn comment_policy(&self) -> Result<CommentPolicy, &str> {
        self.comment_policy
            .as_ref()
            .copied()
            .map_err(String::as_str)
    }
    fn answer_style(&self) -> Result<AnswerStyle, &str> {
        self.answer_style.as_ref().copied().map_err(String::as_str)
    }
    fn decision_style(&self) -> Result<DecisionStyle, &str> {
        self.decision_style
            .as_ref()
            .copied()
            .map_err(String::as_str)
    }
    fn own_rules(&self) -> Result<Option<&crate::own_rules::OwnRules>, &str> {
        self.own_rules
            .as_ref()
            .map(Option::as_ref)
            .map_err(String::as_str)
    }
}

fn index_by_name(catalog: &Result<Vec<CatalogSkill>, String>) -> HashMap<String, usize> {
    catalog
        .as_ref()
        .map(|skills| {
            skills
                .iter()
                .enumerate()
                .map(|(index, skill)| (skill.skill.name.clone(), index))
                .collect()
        })
        .unwrap_or_default()
}

/// Dereferences to the bundle, so code that reads rules, agents and configs takes it as a path.
impl std::ops::Deref for SkillSources {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.bundled
    }
}

impl SkillSources {
    /// The sources of the data folder `workspace_root`.
    pub fn for_workspace(workspace_root: &Path) -> Result<Self, String> {
        let bundled = crate::setup_roots::bundled_root_for(workspace_root)?;
        Ok(Self::new(bundled, workspace_root))
    }

    /// The bundle alone, no packs: for a caller that has no data folder to look in.
    pub fn bundle_only(bundled: PathBuf) -> Self {
        let catalog = BundleOnly(&bundled).catalog();
        let by_name = index_by_name(&catalog);
        Self {
            definitions: Ok(Default::default()),
            workspace_root: bundled.clone(),
            bundled,
            catalog,
            by_name,
            packs: Vec::new(),
            ignored: Vec::new(),
            held: Vec::new(),
            record_problem: None,
            routing_section: String::new(),
            disabled: Ok(BTreeSet::new()),
            replaced: BTreeMap::new(),
            choices: BTreeMap::new(),
            import_origins: Ok(Vec::new()),
            comment_policy: Ok(CommentPolicy::HarnessDefault),
            answer_style: Ok(AnswerStyle::HarnessDefault),
            decision_style: Ok(DecisionStyle::HarnessDefault),
            own_rules: Ok(None),
        }
    }

    /// The sources for a health check: the bundle and, when the caller resolved a data folder, its
    /// packs. The folder is always passed in; nothing here reads settings or the environment.
    pub fn for_health(bundled: &Path, workspace_root: Option<&Path>) -> Self {
        match workspace_root {
            Some(workspace_root) => Self::new(bundled.to_path_buf(), workspace_root),
            None => Self::bundle_only(bundled.to_path_buf()),
        }
    }

    /// The bundle at `bundled` and the packs in `workspace_root`.
    pub fn new(bundled: PathBuf, workspace_root: &Path) -> Self {
        #[cfg(test)]
        reads::count();
        let bundle_catalog = crate::skill_discovery::discover_skill_catalog(&bundled);
        let bundle_names: HashSet<String> = bundle_catalog
            .as_ref()
            .map(|skills| skills.iter().map(|skill| skill.name.clone()).collect())
            .unwrap_or_default();
        // The user's choices of a pack skill over a bundled one. A file that cannot be used counts
        // as no choice here and fails the skills surface closed below.
        let preferred = crate::preferred_pack_skills::load(workspace_root);
        let no_choice = BTreeMap::new();
        let chosen = preferred.as_ref().unwrap_or(&no_choice);
        let definitions = crate::skill_definitions::load(workspace_root);
        let (packs, ignored) = scan_packs(workspace_root, &bundle_names, chosen, &definitions);
        // A chosen name whose pack skill is active.
        let active_choice = |name: &str| {
            chosen.get(name).filter(|pack| {
                packs.iter().any(|report| {
                    report.name == **pack
                        && report.skills.iter().any(|skill| {
                            skill.name == name && skill.state == PackSkillState::Active
                        })
                })
            })
        };
        // The catalog with the bundled skill of every name in `out` left out.
        let build = |out: &BTreeMap<String, String>| {
            let mut catalog = bundle_catalog
                .clone()
                .map(|skills| {
                    skills
                        .into_iter()
                        .filter(|skill| !out.contains_key(&skill.name))
                        .map(|skill| CatalogSkill {
                            skill,
                            pack: None,
                            security: Default::default(),
                        })
                        .collect::<Vec<_>>()
                })
                .map_err(|error| error.message().to_string());
            if let Ok(skills) = catalog.as_mut() {
                for pack in &packs {
                    for skill in &pack.skills {
                        if skill.state != PackSkillState::Active {
                            continue;
                        }
                        if let Some(discovered) = &skill.discovered {
                            skills.push(CatalogSkill {
                                security: skill.security.clone(),
                                skill: discovered.clone(),
                                pack: Some(pack.name.clone()),
                            });
                        }
                    }
                }
            }
            catalog
        };
        // First with every chosen name out: a chosen pack skill that is installed and cannot be
        // read now (its pack is gone, refused or broken) is then held, as any pack skill is. Only a
        // name that is neither active nor held goes back to the bundle: a pack that is away must
        // not have its copies written over and then flip back.
        let every_choice: BTreeMap<String, String> = chosen
            .iter()
            .filter(|(name, _)| bundle_names.contains(*name))
            .map(|(name, pack)| (name.clone(), pack.clone()))
            .collect();
        let (held_with_choices, unusable_record) =
            compute_held(workspace_root, &packs, &build(&every_choice));
        // While the record cannot be used, a held skill names no pack: the installed copy of a
        // chosen name may be the pack's, so it is held and not written over.
        let replaced: BTreeMap<String, String> = every_choice
            .into_iter()
            .filter(|(name, pack)| {
                active_choice(name).is_some()
                    || held_with_choices.iter().any(|held| {
                        held.name == *name && (held.pack == *pack || unusable_record.is_some())
                    })
            })
            .collect();
        let catalog = build(&replaced);
        let by_name = index_by_name(&catalog);
        let (mut held, record_problem) = compute_held(workspace_root, &packs, &catalog);
        // A folder an import was read from stays the user's; without a usable import record the
        // app cannot tell which, so the skills surface fails closed like an unusable choice file,
        // through the disabled list, which every reader that installs skills or composes rules
        // already checks.
        let import_origins = crate::commands::import_origins(workspace_root);
        // An origin of a name the bundle ships protects its folder only while that import is in
        // place: once it is removed, the bundled skill meets the folder again, a conflict while
        // the user's copy is there and installed once it is gone.
        let import_origins = import_origins.map(|origins| {
            let in_place: HashSet<&str> = packs
                .iter()
                .filter(|pack| pack.name == IMPORTED_PACK)
                .flat_map(|pack| pack.skills.iter().map(|skill| skill.name.as_str()))
                .collect();
            origins
                .into_iter()
                .map(|(folder, name, released)| {
                    let removed = bundle_names.contains(&name) && !in_place.contains(name.as_str());
                    (folder, name, released || removed)
                })
                .collect()
        });
        let disabled = match (&preferred, &import_origins) {
            (Err(problem), _) | (_, Err(problem)) => Err(problem.clone()),
            _ => crate::disabled_skills::load(workspace_root),
        };
        // A disabled skill is wanted nowhere, so its copies are retired even while its pack cannot
        // be read.
        if let Ok(disabled) = &disabled {
            held.retain(|held| !disabled.contains(&held.name));
        }
        let routing_section = render_routing(&packs, &catalog, &disabled);
        let choices = chosen.clone();
        let comment_policy = crate::comment_policy::load(workspace_root);
        let answer_style = crate::answer_style::load(workspace_root);
        let decision_style = crate::decision_style::load(workspace_root);
        let home = crate::agent_targets::home_dir().ok();
        let own_rules = crate::own_rules::load(workspace_root, home.as_deref());
        Self {
            bundled,
            definitions,
            workspace_root: workspace_root.to_path_buf(),
            catalog,
            by_name,
            packs,
            ignored,
            held,
            record_problem,
            routing_section,
            disabled,
            replaced,
            choices,
            import_origins,
            comment_policy,
            answer_style,
            decision_style,
            own_rules,
        }
    }

    /// The pack whose skill stands in for the bundled skill `name` by the user's choice.
    pub fn replaced_by(&self, name: &str) -> Option<&str> {
        self.replaced.get(name).map(String::as_str)
    }

    /// The same sources with no skill disabled, whatever `disabled-skills.json` says: for
    /// uninstall, which removes the app's copies of every skill and must not be blocked by a file
    /// that cannot be read.
    pub fn ignoring_disabled(&self) -> Self {
        let disabled = Ok(BTreeSet::new());
        Self {
            routing_section: render_routing(&self.packs, &self.catalog, &disabled),
            disabled,
            ..self.clone()
        }
    }

    /// The routing lines of `pack` in the rules block, and how many name a disabled skill (see
    /// [`routed_lines`]).
    pub fn routing_of(&self, pack: &PackReport) -> (Vec<String>, usize) {
        routed_lines(pack, &self.disabled)
    }

    /// Whether the user disabled the skill `name`. False while `disabled-skills.json` cannot be
    /// read: callers that install skills fail on that before they ask.
    pub fn is_disabled(&self, name: &str) -> bool {
        self.disabled
            .as_ref()
            .is_ok_and(|disabled| disabled.contains(name))
    }

    /// The folder a source file must stay inside: its pack folder, or the bundle.
    pub fn source_root_of(&self, source: &Path) -> PathBuf {
        let packs = packs_dir(&self.workspace_root);
        self.packs
            .iter()
            .map(|pack| packs.join(&pack.name))
            .find(|dir| source.starts_with(dir))
            .unwrap_or_else(|| self.bundled.clone())
    }

    fn find(&self, name: &str) -> Option<&CatalogSkill> {
        let index = *self.by_name.get(name)?;
        self.catalog.as_ref().ok()?.get(index)
    }

    pub fn packs(&self) -> &[PackReport] {
        &self.packs
    }

    /// Entries of `packs/` that were not read, with the reason.
    pub fn ignored(&self) -> &[(String, String)] {
        &self.ignored
    }

    /// Why `pack-skills.json` cannot be used. While it cannot, every installed skill the catalog
    /// lacks is held (see [`HeldSkill`]), since the app cannot tell which pack it came from.
    pub fn record_problem(&self) -> Option<&str> {
        self.record_problem.as_deref()
    }

    /// The folders imports were read from (`~/...` or absolute), or why the import record cannot be
    /// used. See [`crate::setup_transaction::ImportOrigins`].
    pub fn import_origins(&self) -> Result<&[(String, String, bool)], &str> {
        self.import_origins.as_deref().map_err(String::as_str)
    }

    /// Every stored choice of a pack skill over a bundled one, by skill name. A choice that is in
    /// use is also in [`Self::replaced_by`]; the others are listed so the user can clear them.
    pub fn choices(&self) -> &BTreeMap<String, String> {
        &self.choices
    }

    pub fn held(&self) -> &[HeldSkill] {
        &self.held
    }

    /// Names of the held skills: not to be planned for removal.
    pub fn held_names(&self) -> HashSet<&str> {
        self.held.iter().map(|held| held.name.as_str()).collect()
    }

    /// Digest and mode of the same pack file that produced the security review.
    pub(crate) fn checked_file(
        &self,
        file: &crate::artifact_registry::SkillFileRef,
    ) -> Result<Option<&(String, bool)>, String> {
        let Some(entry) = self
            .find(file.skill.as_str())
            .filter(|entry| entry.pack.is_some())
        else {
            return Ok(None);
        };
        entry
            .security
            .files
            .get(file.rel.as_str())
            .map(Some)
            .ok_or_else(|| "The pack changed during review. Preview again.".into())
    }

    /// The pack the catalog takes the skill `name` from; `None` for a bundled skill.
    pub fn pack_of(&self, name: &str) -> Option<&str> {
        self.find(name)?.pack.as_deref()
    }

    /// The pack `pack-skills.json` records each skill under that the catalog lacks (one that left
    /// its pack, or whose pack is gone or forgotten), by name. Empty while the record cannot be
    /// used. A name recorded under two packs takes the first in name order.
    pub fn recorded_packs_outside_catalog(&self) -> BTreeMap<String, String> {
        let recorded = read_recorded(&self.workspace_root);
        if recorded.problem.is_some() {
            return BTreeMap::new();
        }
        let mut packs = BTreeMap::new();
        for (pack, names) in recorded.packs {
            for name in names {
                if self.find(&name).is_none() {
                    packs.entry(name).or_insert_with(|| pack.clone());
                }
            }
        }
        packs
    }

    /// Pack skills the catalog holds, by name.
    fn active_pack_skills(&self) -> BTreeMap<&str, &str> {
        self.catalog
            .as_ref()
            .map(|skills| {
                skills
                    .iter()
                    .filter_map(|skill| {
                        skill
                            .pack
                            .as_deref()
                            .map(|pack| (skill.skill.name.as_str(), pack))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// The routing section of `packs`. A bundle that does not load plans nothing, so its packs route
/// nothing either.
fn render_routing(
    packs: &[PackReport],
    catalog: &Result<Vec<CatalogSkill>, String>,
    disabled: &Result<BTreeSet<String>, String>,
) -> String {
    if catalog.is_err() {
        return String::new();
    }
    let routed: Vec<(&str, Vec<String>)> = packs
        .iter()
        .map(|pack| (pack.name.as_str(), routed_lines(pack, disabled).0))
        .collect();
    crate::pack_routing::render_section(
        routed.iter().map(|(name, lines)| (*name, lines.as_slice())),
    )
}

/// The routing lines of `pack` that go into the rules block, and how many are left out because
/// they name a disabled skill or a skill of the pack a bundled one shadows. While
/// `disabled-skills.json` cannot be read no line is left out for a disabled skill: the rules
/// sources are unavailable then.
pub fn routed_lines(
    pack: &PackReport,
    disabled: &Result<BTreeSet<String>, String>,
) -> (Vec<String>, usize) {
    let lines = pack.routing.lines();
    // A skill of the pack that a bundled one shadows is not installed: its lines are left out.
    let shadowed: BTreeSet<String> = pack
        .skills
        .iter()
        .filter(|skill| skill.state == PackSkillState::Shadowed)
        .map(|skill| skill.name.clone())
        .collect();
    let disabled = disabled.as_ref().ok();
    let kept: Vec<String> = lines
        .iter()
        .filter(|line| {
            !crate::pack_routing::names_any(line, &shadowed)
                && !disabled.is_some_and(|disabled| crate::pack_routing::names_any(line, disabled))
        })
        .cloned()
        .collect();
    let left_out = lines.len() - kept.len();
    (kept, left_out)
}

/// Counts, per thread, how often the catalog was read, so a test can hold a plan, an apply or a
/// diff to one read.
#[cfg(test)]
pub(crate) mod reads {
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<usize> = const { Cell::new(0) };
    }

    pub(super) fn count() {
        COUNT.with(|count| count.set(count.get() + 1));
    }

    /// Reads of the catalog on this thread so far.
    pub(crate) fn total() -> usize {
        COUNT.with(Cell::get)
    }
}

/// Makes, per thread, every write of `pack-skills.json` fail, so a test can tell what an apply does
/// when the record cannot be saved (a full disk, an unwritable state folder).
#[cfg(test)]
pub(crate) mod failing_writes {
    use std::cell::Cell;

    thread_local! {
        static ON: Cell<bool> = const { Cell::new(false) };
    }

    pub(crate) fn set(on: bool) {
        ON.with(|cell| cell.set(on));
    }

    pub(super) fn on() -> bool {
        ON.with(Cell::get)
    }
}

// ── Reading packs ──

/// A skill found in a pack before name conflicts are decided.
struct Candidate {
    security: crate::skill_security::Report,
    /// Directory name.
    label: String,
    /// The `name` the skill declares, when it could be read, valid or not.
    declared_name: Option<String>,
    outcome: Result<DiscoveredSkill, String>,
}

fn scan_packs(
    workspace_root: &Path,
    bundle_names: &HashSet<String>,
    chosen: &BTreeMap<String, String>,
    definitions: &Result<crate::skill_definitions::Definitions, String>,
) -> (Vec<PackReport>, Vec<(String, String)>) {
    let dir = packs_dir(workspace_root);
    let mut ignored = Vec::new();
    match fs::symlink_metadata(&dir) {
        Err(_) => return (Vec::new(), ignored),
        Ok(meta) if meta.file_type().is_symlink() => {
            ignored.push((
                PACKS_DIR.to_string(),
                "refusing a symlinked packs folder".to_string(),
            ));
            return (Vec::new(), ignored);
        }
        Ok(meta) if !meta.is_dir() => return (Vec::new(), ignored),
        Ok(meta) => {
            if let Err(reason) = check_trusted_path(&dir, workspace_root, &meta, "the packs folder")
            {
                ignored.push((PACKS_DIR.to_string(), reason));
                return (Vec::new(), ignored);
            }
        }
    }
    let Ok(entries) = fs::read_dir(&dir) else {
        ignored.push((
            PACKS_DIR.to_string(),
            "cannot read the packs folder".to_string(),
        ));
        return (Vec::new(), ignored);
    };
    let mut names: Vec<(String, fs::FileType)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some((name, entry.file_type().ok()?))
        })
        .filter(|(name, _)| !name.starts_with('.'))
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));

    let mut pending: Vec<(String, Result<Vec<Candidate>, String>)> = Vec::new();
    for (name, kind) in names {
        if kind.is_symlink() {
            ignored.push((name, "refusing a symlinked pack".to_string()));
            continue;
        }
        if !kind.is_dir() {
            continue;
        }
        if !valid_pack_name(&name) {
            ignored.push((
                name,
                "not a pack name (lowercase letters, digits and hyphens, at most 64)".to_string(),
            ));
            continue;
        }
        if pending.len() >= MAX_PACKS {
            ignored.push((name, format!("more than {MAX_PACKS} packs")));
            continue;
        }
        let outcome = definitions.as_ref().map_err(Clone::clone).and_then(|list| {
            let mut candidates = scan_pack(&dir.join(&name), workspace_root)?;
            for item in &mut candidates {
                if let Err(problem) = list.check_report(&item.security) {
                    item.outcome = Err(problem);
                }
            }
            Ok(candidates)
        });
        pending.push((name, outcome));
    }

    // Bundle wins, except where the user chose this pack for the name; among the rest, a name two
    // pack skills share is an error for both.
    let mut claims: HashMap<String, Vec<String>> = HashMap::new();
    for (pack, outcome) in &pending {
        if let Ok(candidates) = outcome {
            for candidate in candidates {
                if let Ok(skill) = &candidate.outcome {
                    if !shadowed_by_bundle(&skill.name, pack, bundle_names, chosen) {
                        claims
                            .entry(skill.name.clone())
                            .or_default()
                            .push(pack.clone());
                    }
                }
            }
        }
    }

    let mut reports = Vec::new();
    for (pack, outcome) in pending {
        match outcome {
            Err(reason) => reports.push(PackReport {
                name: pack,
                refused: Some(reason),
                skills: Vec::new(),
                routing: PackRouting::None,
            }),
            Ok(candidates) => {
                let mut skills = Vec::new();
                for candidate in candidates {
                    skills.push(report_candidate(
                        &pack,
                        candidate,
                        bundle_names,
                        chosen,
                        &claims,
                    ));
                }
                skills.sort_by(|a, b| a.name.cmp(&b.name));
                // Only the pack's own skills may be routed to: active ones, and shadowed ones,
                // whose lines are left out (see [`routed_lines`]), so going back to the bundled
                // skill after "Use mine" does not make the whole file invalid. A held skill is
                // not in the catalog, so it is neither.
                let own: BTreeSet<&str> = skills
                    .iter()
                    .filter(|skill| {
                        matches!(
                            skill.state,
                            PackSkillState::Active | PackSkillState::Shadowed
                        )
                    })
                    .map(|skill| skill.name.as_str())
                    .collect();
                let routing = crate::pack_routing::read(&dir.join(&pack), &own);
                reports.push(PackReport {
                    name: pack,
                    refused: None,
                    skills,
                    routing,
                });
            }
        }
    }
    (reports, ignored)
}

/// Whether the bundle's skill `name` shadows the one `pack` ships: always, unless the user chose
/// this pack for the name.
fn shadowed_by_bundle(
    name: &str,
    pack: &str,
    bundle_names: &HashSet<String>,
    chosen: &BTreeMap<String, String>,
) -> bool {
    bundle_names.contains(name) && chosen.get(name).map(String::as_str) != Some(pack)
}

fn report_candidate(
    pack: &str,
    candidate: Candidate,
    bundle_names: &HashSet<String>,
    chosen: &BTreeMap<String, String>,
    claims: &HashMap<String, Vec<String>>,
) -> PackSkillReport {
    let skill = match candidate.outcome {
        Err(reason) => {
            // The name the skill declares, so a recorded skill is found even when it broke.
            let name = candidate
                .declared_name
                .unwrap_or_else(|| candidate.label.clone());
            return PackSkillReport {
                security: candidate.security,
                bundled_name: bundle_names.contains(&name),
                name,
                folder: candidate.label,
                description: String::new(),
                state: PackSkillState::Error,
                reason,
                relative_path: String::new(),
                discovered: None,
            };
        }
        Ok(skill) => skill,
    };
    let (state, reason) = if shadowed_by_bundle(&skill.name, pack, bundle_names, chosen) {
        (
            PackSkillState::Shadowed,
            "the bundle ships a skill with this name; the bundle's version is used".to_string(),
        )
    } else {
        let owners = claims.get(&skill.name).map(Vec::as_slice).unwrap_or(&[]);
        if owners.len() > 1 {
            let mut others: Vec<String> = Vec::new();
            for owner in owners {
                let label = if owner == pack {
                    // Two skills of one pack with one name.
                    format!("{owner} (a second skill)")
                } else {
                    owner.clone()
                };
                if !others.contains(&label) {
                    others.push(label);
                }
            }
            (
                PackSkillState::Error,
                format!(
                    "another pack skill has this name too (packs: {}); none of them is used",
                    others.join(", ")
                ),
            )
        } else {
            (PackSkillState::Active, String::new())
        }
    };
    PackSkillReport {
        security: candidate.security,
        name: skill.name.clone(),
        folder: candidate.label,
        description: skill.description.clone(),
        state,
        reason,
        relative_path: skill.relative_path.clone(),
        bundled_name: bundle_names.contains(&skill.name),
        discovered: Some(skill),
    }
}

/// The effective user id of this process. `std` has no accessor and the crate has no `libc`
/// dependency, so this declares the one C function it needs; `geteuid` is always linked on Unix.
#[cfg(unix)]
pub(crate) fn effective_uid() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` takes no arguments, has no preconditions and cannot fail.
    unsafe { geteuid() }
}

/// Why a pack entry cannot be trusted: writable by everyone or by a group other than the user's
/// private group ([`crate::path_safety::user_private_gid`]), or owned by someone else than the
/// current user (Unix); a symlink or junction (Windows). `what` names the entry in the reason.
pub(crate) fn check_trusted(meta: &fs::Metadata, what: &str) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let private_group = Some(meta.gid()) == crate::path_safety::user_private_gid();
        if crate::path_safety::others_can_write(meta.permissions().mode(), private_group) {
            return Err(format!(
                "refusing {what}: it is writable by its group or by everyone; run chmod go-w on it"
            ));
        }
        if meta.uid() != effective_uid() {
            return Err(format!(
                "refusing {what}: it is not owned by the current user; run chown on it"
            ));
        }
        Ok(())
    }
    #[cfg(windows)]
    {
        if meta.file_type().is_symlink() {
            return Err(format!("refusing {what}: it is a symlink or junction"));
        }
        Ok(())
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (meta, what);
        Ok(())
    }
}

/// Checks the entry and, on Windows, each ancestor through the trusted root for symlinks and junctions.
/// Unix keeps its existing metadata checks on the entry only.
pub(crate) fn check_trusted_path(
    path: &Path,
    trusted_root: &Path,
    meta: &fs::Metadata,
    what: &str,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        // `path` must be lexically under `trusted_root`: the walk only stops on equality with it
        // and otherwise runs out of parents, which fails closed.
        let mut current = path;
        loop {
            let ancestor =
                fs::symlink_metadata(current).map_err(|_| format!("cannot inspect {what}"))?;
            if ancestor.file_type().is_symlink() {
                return Err(format!("refusing {what}: it is a symlink or junction"));
            }
            if current == trusted_root {
                break;
            }
            current = current
                .parent()
                .ok_or_else(|| format!("cannot inspect {what}"))?;
        }
    }
    #[cfg(not(windows))]
    let _ = (path, trusted_root);
    check_trusted(meta, what)
}

/// Reads one pack folder. `Err` is the reason the whole pack is refused.
fn scan_pack(pack_dir: &Path, trusted_root: &Path) -> Result<Vec<Candidate>, String> {
    let meta = fs::symlink_metadata(pack_dir).map_err(|e| format!("cannot read the pack: {e}"))?;
    if meta.file_type().is_symlink() {
        return Err("refusing a symlinked pack".to_string());
    }
    check_trusted_path(pack_dir, trusted_root, &meta, "a pack folder")?;
    let skills_dir = pack_dir.join("skills");
    // Only a skills folder that is not there at all means "no skills". One that cannot be looked
    // at, or is no folder, must not read as an empty pack: that would retire everything installed.
    match fs::symlink_metadata(&skills_dir) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("cannot read the skills folder: {error}")),
        Ok(meta) if meta.file_type().is_symlink() => {
            return Err("refusing a symlinked skills folder".to_string())
        }
        Ok(meta) if !meta.is_dir() => return Err("skills is not a folder".to_string()),
        Ok(meta) => check_trusted_path(&skills_dir, trusted_root, &meta, "the skills folder")?,
    }
    let mut seen = 0usize;
    reject_links_below(&skills_dir, trusted_root, 0, &mut seen)?;

    let mut candidates = Vec::new();
    let mut entries = sorted_dirs(&skills_dir)?;
    entries.retain(|(name, _)| !name.starts_with('.'));
    for (entry_name, entry_path) in entries {
        let root_skill_md = entry_path.join("SKILL.md");
        if root_skill_md.is_file() {
            candidates.push(candidate(
                pack_dir,
                &entry_path,
                &root_skill_md,
                &entry_name,
                "",
                true,
            ));
            continue;
        }
        let Ok(subs) = sorted_dirs(&entry_path) else {
            candidates.push(Candidate {
                security: Default::default(),
                label: entry_name,
                declared_name: None,
                outcome: Err("cannot read the group folder".to_string()),
            });
            continue;
        };
        for (sub_name, sub_path) in subs {
            if sub_name.starts_with('.') {
                continue;
            }
            let grouped = sub_path.join("SKILL.md");
            if grouped.is_file() {
                candidates.push(candidate(
                    pack_dir,
                    &sub_path,
                    &grouped,
                    &sub_name,
                    &entry_name,
                    false,
                ));
            } else if crate::skill_discovery::has_deeper_skill_md(&sub_path) {
                candidates.push(Candidate {
                    security: Default::default(),
                    label: sub_name,
                    declared_name: None,
                    outcome: Err(
                        "skill nesting deeper than one group level is not supported".to_string()
                    ),
                });
            }
        }
    }
    Ok(candidates)
}

/// The sub-directories of `dir` (links are rejected before this runs), sorted by name.
fn sorted_dirs(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("read error in {}: {e}", dir.display()))?;
        let kind = entry
            .file_type()
            .map_err(|e| format!("file type error for {}: {e}", entry.path().display()))?;
        if !kind.is_dir() {
            continue;
        }
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| format!("non-UTF-8 file name in {}", dir.display()))?;
        out.push((name, entry.path()));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(out)
}

/// Refuses the pack on a symlink or any other link-like entry below `dir`, on an entry that is
/// writable by others or not owned by the current user ([`check_trusted`], Unix), and on a tree too
/// big to read. Dot entries (`.git`) are never read, so they are not walked.
fn reject_links_below(
    dir: &Path,
    trusted_root: &Path,
    depth: usize,
    seen: &mut usize,
) -> Result<(), String> {
    if depth > MAX_TREE_DEPTH {
        return Err("pack skills nested too deep".to_string());
    }
    let entries = fs::read_dir(dir).map_err(|e| format!("cannot read {}: {e}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("read error in {}: {e}", dir.display()))?;
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        *seen += 1;
        if *seen > MAX_TREE_ENTRIES {
            return Err("pack skills hold too many files".to_string());
        }
        let kind = entry
            .file_type()
            .map_err(|e| format!("file type error for {}: {e}", entry.path().display()))?;
        if kind.is_symlink() {
            return Err(format!(
                "refusing a symlink in the pack: {}",
                entry.path().display()
            ));
        }
        let meta = entry
            .metadata()
            .map_err(|e| format!("cannot read {}: {e}", entry.path().display()))?;
        check_trusted_path(
            &entry.path(),
            trusted_root,
            &meta,
            &entry.path().display().to_string(),
        )?;
        if kind.is_dir() {
            reject_links_below(&entry.path(), trusted_root, depth + 1, seen)?;
        }
    }
    Ok(())
}

fn candidate(
    pack_dir: &Path,
    skill_dir: &Path,
    skill_md: &Path,
    fallback_name: &str,
    group: &str,
    check_nesting: bool,
) -> Candidate {
    let mut security = crate::skill_security::Report::default();
    let mut declared_name = None;
    let outcome = (|| {
        if check_nesting && crate::skill_discovery::has_deeper_skill_md(skill_dir) {
            return Err("skill nesting deeper than one group level is not supported".to_string());
        }
        let metadata = crate::skill_discovery::read_skill_metadata(skill_md, fallback_name);
        declared_name = metadata
            .as_ref()
            .map(|(name, _, _)| name.clone())
            .ok()
            .or_else(|| crate::skill_discovery::declared_skill_name(skill_md));
        let (name, description, mut targets) = metadata?;
        // As in Import skill: a pack is often a repository cloned from elsewhere.
        let text = crate::skill_discovery::read_skill_md_capped(skill_md)?;
        security.check(
            "SKILL.md",
            text.as_bytes(),
            crate::safe_filesystem::file_is_executable(skill_md)?,
        )?;
        if text.contains(crate::skill_discovery::hides_or_reorders_text) {
            return Err(
                "SKILL.md holds hidden Unicode tag or bidi override characters, which can hide or \
                 reorder text"
                    .to_string(),
            );
        }
        // `targets` is Riggverk's own key, outside the Agent Skills spec: a pack skill without it
        // (any skill taken from elsewhere) is for every harness. A target it does name must exist.
        if targets.is_empty() {
            targets = crate::agent_skill_targets::VALID_SKILL_AGENTS
                .iter()
                .map(|target| target.to_string())
                .collect();
        }
        if crate::artifact_registry::SkillName::new(name.as_str()).is_none() {
            return Err(format!("invalid skill name: {name:?}"));
        }
        let skill = DiscoveredSkill {
            name,
            description,
            targets,
            group: group.to_string(),
            source_dir: skill_dir.to_path_buf(),
            skill_md_path: skill_md.to_path_buf(),
            relative_path: skill_md
                .strip_prefix(pack_dir)
                .unwrap_or(skill_md)
                .to_string_lossy()
                .replace('\\', "/"),
        };
        crate::skill_discovery::validate_skill_targets(std::slice::from_ref(&skill))?;
        for rel in crate::skill_discovery::skill_support_files(skill_dir)? {
            if crate::artifact_registry::SkillRelPath::new(rel.as_str()).is_none() {
                return Err(format!(
                    "a supporting file the installer cannot represent: {rel}"
                ));
            }
            if crate::skill_security::private_path(&rel) {
                return Err("A private file type cannot be installed".into());
            }
            let bytes =
                fs::read(skill_dir.join(&rel)).map_err(|e| format!("cannot read {rel}: {e}"))?;
            security.check(
                &rel,
                &bytes,
                crate::safe_filesystem::file_is_executable(&skill_dir.join(&rel))?,
            )?;
            if crate::skill_discovery::file_hides_or_reorders_text(&bytes) {
                return Err(crate::skill_discovery::support_file_hides_text(&rel));
            }
        }
        Ok(skill)
    })();
    // A skill that failed before its metadata was read still has a declared name worth keeping.
    let declared_name =
        declared_name.or_else(|| crate::skill_discovery::declared_skill_name(skill_md));
    Candidate {
        security,
        label: fallback_name.to_string(),
        declared_name,
        outcome,
    }
}

// ── Held skills ──

fn compute_held(
    workspace_root: &Path,
    packs: &[PackReport],
    catalog: &Result<Vec<CatalogSkill>, String>,
) -> (Vec<HeldSkill>, Option<String>) {
    let Ok(catalog) = catalog else {
        // A bundle that does not load is reported elsewhere; nothing is planned from it either.
        return (Vec::new(), None);
    };
    let Recorded {
        packs: recorded,
        forgotten,
        problem,
    } = read_recorded(workspace_root);
    let in_catalog: HashSet<&str> = catalog.iter().map(|s| s.skill.name.as_str()).collect();
    if let Some(problem) = problem {
        // Fail closed: without the record, any installed skill the catalog lacks may be a pack
        // skill. Only the skills the app itself retired are left to the normal retirement.
        let retired = |name: &str| {
            crate::managed_bootstrap::REMOVED_SKILL_NAMES.contains(&name)
                || name == crate::managed_bootstrap::LEGACY_SCOUT_AGENT
        };
        let mut names: Vec<String> = installed_skill_names(workspace_root)
            .into_iter()
            .filter(|name| !in_catalog.contains(name.as_str()) && !retired(name))
            .collect();
        names.sort();
        let held = names
            .into_iter()
            .map(|name| HeldSkill {
                pack: String::new(),
                name,
                state: HeldState::Missing,
                reason: problem.clone(),
            })
            .collect();
        return (held, Some(problem));
    }
    if recorded.is_empty() {
        return (Vec::new(), None);
    }
    let installed = installed_skill_names(workspace_root);
    let mut held = Vec::new();
    for (pack, names) in recorded {
        // A forgotten pack's skills are retired like any other: nothing is held for it.
        if forgotten.contains(&pack) {
            continue;
        }
        for name in names {
            // Only what the app installed can be held; a name never installed, or since removed
            // (uninstall, rollback), has nothing to protect.
            if in_catalog.contains(name.as_str()) || !installed.contains(&name) {
                continue;
            }
            let report = packs.iter().find(|report| report.name == pack);
            let (state, reason) = match report {
                None => (HeldState::Missing, "pack missing".to_string()),
                Some(report) => match &report.refused {
                    Some(reason) => (HeldState::Missing, format!("pack refused: {reason}")),
                    // A present pack with no skill in it at all, while a skill of it is installed:
                    // an emptied or unreadable checkout is told apart from a removal by the user
                    // forgetting the pack. The imported pack is no checkout: the app removed it.
                    None if report.skills.is_empty() && pack != IMPORTED_PACK => (
                        HeldState::Missing,
                        "the pack holds no skills now".to_string(),
                    ),
                    None => match report
                        .skills
                        .iter()
                        .find(|skill| skill.name == name || skill.folder == name)
                    {
                        Some(skill) => (HeldState::Error, skill.reason.clone()),
                        None => match report
                            .skills
                            .iter()
                            .find(|skill| skill.state == PackSkillState::Error)
                        {
                            // Present and loaded, and the skill is not in it: removed on purpose,
                            // unless a skill of the pack is broken in a way that hides its name.
                            None => continue,
                            Some(broken) => (
                                HeldState::Error,
                                format!(
                                    "a skill of this pack cannot be read, and may be this one ({}: {})",
                                    broken.folder, broken.reason
                                ),
                            ),
                        },
                    },
                },
            };
            held.push(HeldSkill {
                pack: pack.clone(),
                name,
                state,
                reason,
            });
        }
    }
    (held, None)
}

// ── pack-skills.json ──

type Packs = BTreeMap<String, BTreeSet<String>>;

#[derive(Debug, Default, Serialize, Deserialize)]
struct RecordDocument {
    #[serde(default)]
    schema_version: u32,
    #[serde(default)]
    packs: Packs,
    /// Packs the user forgot: their entries stay until an apply has retired their skills, so a
    /// rolled-back apply puts the file back as it was after the choice.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    forgotten: BTreeSet<String>,
}

enum Stored {
    Absent,
    Usable(Record),
    /// Valid JSON of another schema version.
    Foreign,
    Unusable,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Record {
    packs: Packs,
    forgotten: BTreeSet<String>,
}

/// What `pack-skills.json` holds. A file that exists and cannot be used is a `problem`, never an
/// empty record.
struct Recorded {
    packs: Packs,
    forgotten: BTreeSet<String>,
    problem: Option<String>,
}

fn record_path(workspace_root: &Path) -> PathBuf {
    crate::workspace_layout::state_file(workspace_root, PACK_SKILLS_FILE)
}

fn read_stored(workspace_root: &Path) -> Stored {
    let path = record_path(workspace_root);
    if crate::path_safety::reject_symlink_parent_chain(&path, workspace_root, "pack skills")
        .is_err()
        || crate::path_safety::reject_symlink(&path, "pack skills").is_err()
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
        .and_then(|raw| serde_json::from_str::<RecordDocument>(&raw).ok())
    else {
        return Stored::Unusable;
    };
    if document.schema_version != SCHEMA_VERSION {
        return Stored::Foreign;
    }
    Stored::Usable(Record {
        packs: document.packs,
        forgotten: document.forgotten,
    })
}

const FOREIGN_RECORD: &str = "pack-skills.json was written by another version of Riggverk, so installed pack skills are kept as they are; update the app or move the file away";
const UNUSABLE_RECORD: &str = "pack-skills.json cannot be read, so installed pack skills are kept as they are; fix or remove the file";

fn read_recorded(workspace_root: &Path) -> Recorded {
    let (record, problem) = match read_stored(workspace_root) {
        Stored::Usable(record) => (record, None),
        Stored::Absent => (Record::default(), None),
        Stored::Foreign => (Record::default(), Some(FOREIGN_RECORD.to_string())),
        Stored::Unusable => (Record::default(), Some(UNUSABLE_RECORD.to_string())),
    };
    Recorded {
        packs: record.packs,
        forgotten: record.forgotten,
        problem,
    }
}

fn write_record(workspace_root: &Path, after: Record) -> Result<(), String> {
    let before = match read_stored(workspace_root) {
        Stored::Usable(record) => record,
        Stored::Absent | Stored::Unusable => Record::default(),
        Stored::Foreign => return Err(FOREIGN_RECORD.to_string()),
    };
    if before == after {
        return Ok(());
    }
    #[cfg(test)]
    if failing_writes::on() {
        return Err("write pack skills: failure injected by a test".to_string());
    }
    let document = RecordDocument {
        schema_version: SCHEMA_VERSION,
        packs: after.packs,
        forgotten: after.forgotten,
    };
    let raw = serde_json::to_vec_pretty(&document)
        .map_err(|error| format!("serialize pack skills: {error}"))?;
    crate::managed_state::ensure_data_folder(workspace_root)?;
    crate::safe_filesystem::write_regular_file_atomic(
        &record_path(workspace_root),
        &raw,
        workspace_root,
    )
    .map_err(|error| format!("write pack skills: {error}"))
}

/// Names of the skills the managed state holds a file of.
pub(crate) fn installed_skill_names(workspace_root: &Path) -> HashSet<String> {
    crate::managed_state::read_managed_state(workspace_root)
        .map(|state| {
            state
                .artifacts
                .iter()
                .filter_map(|record| {
                    crate::managed_bootstrap::artifact_from_identity(&record.identity)
                        .ok()?
                        .as_skill_file()
                })
                .map(|file| file.skill.as_str().to_string())
                .collect()
        })
        .unwrap_or_default()
}

/// Whether `name` no longer comes from `pack`: the pack is present and read, holds skills, none
/// of them is a skill of that name it provides (one the bundle shadows is not: the installed copy
/// is the bundle's) and none is broken in a way that could hide it.
fn retired_from_present_pack(packs: &[PackReport], pack: &str, name: &str) -> bool {
    let Some(report) = packs.iter().find(|report| report.name == pack) else {
        return false;
    };
    report.refused.is_none()
        && !report.skills.is_empty()
        && !report.skills.iter().any(|skill| {
            (skill.name == name || skill.folder == name) && skill.state != PackSkillState::Shadowed
        })
        && !report
            .skills
            .iter()
            .any(|skill| skill.state == PackSkillState::Error)
}

/// Records the installed pack skills after a successful transaction. The record is merged, not
/// rebuilt: an entry stays unless its skill was retired from a pack that is present, or its pack
/// was forgotten. The file is outside the transaction's rollback of files, so an entry that a
/// later rollback of an uninstall needs must not have been dropped meanwhile.
pub fn record_after_transaction(
    workspace_root: &Path,
    sources: &SkillSources,
) -> Result<(), String> {
    // A file that cannot be used is left alone (a rewrite would lose what it said) and is reported
    // where the skills it should cover are listed, not on every apply.
    if sources.record_problem().is_some() {
        return Ok(());
    }
    let mut record = match read_stored(workspace_root) {
        Stored::Usable(record) => record,
        _ => Record::default(),
    };
    for pack in std::mem::take(&mut record.forgotten) {
        record.packs.remove(&pack);
    }
    for (pack, names) in record.packs.iter_mut() {
        names.retain(|name| !retired_from_present_pack(sources.packs(), pack, name));
    }
    let installed = installed_skill_names(workspace_root);
    for (name, pack) in sources.active_pack_skills() {
        if installed.contains(name) {
            record
                .packs
                .entry(pack.to_string())
                .or_default()
                .insert(name.to_string());
        }
    }
    record.packs.retain(|_, names| !names.is_empty());
    write_record(workspace_root, record)
}

/// Forgets a pack: its recorded skills stop being held, so the next Install retires their
/// app-owned copies with a backup. Refused while the pack still provides skills. The entry itself
/// is dropped by that Install (see [`record_after_transaction`]).
pub fn forget_pack(workspace_root: &Path, pack: &str) -> Result<usize, String> {
    if !valid_pack_name(pack) {
        return Err(format!("not a pack name: {pack:?}"));
    }
    let sources = SkillSources::for_workspace(workspace_root)?;
    if sources.active_pack_skills().values().any(|p| *p == pack) {
        return Err(format!(
            "pack {pack} is present and provides skills; remove its folder first"
        ));
    }
    let recorded = read_recorded(workspace_root);
    if let Some(problem) = recorded.problem {
        return Err(problem);
    }
    // A pack that provides nothing keeps no claim on a bundled name, also when there is nothing
    // to forget (a choice that was never installed, or one a forget before this left behind): a
    // later folder of its name inherits none.
    let Some(names) = recorded.packs.get(pack) else {
        crate::preferred_pack_skills::drop_pack(workspace_root, pack)?;
        return Err(format!("no installed skills are recorded for pack {pack}"));
    };
    if recorded.forgotten.contains(pack) {
        crate::preferred_pack_skills::drop_pack(workspace_root, pack)?;
        return Err(format!("pack {pack} is already forgotten"));
    }
    let count = names.len();
    let mut forgotten = recorded.forgotten;
    forgotten.insert(pack.to_string());
    write_record(
        workspace_root,
        Record {
            packs: recorded.packs,
            forgotten,
        },
    )?;
    crate::preferred_pack_skills::drop_pack(workspace_root, pack)?;
    Ok(count)
}

// ── pack-skills.json and rollback ──

const RECORD_BACKUP: &str = "pack-skills.previous.json";
const RECORD_ABSENT: &str = "pack-skills.previous.absent";

/// Saves `pack-skills.json` into a transaction's backup folder, as it is before the apply (or a
/// marker that there was none), so a rollback of the transaction puts it back.
pub fn snapshot_record(workspace_root: &Path, backup_dir: &Path) -> Result<(), String> {
    let path = record_path(workspace_root);
    let (name, raw) = match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (RECORD_ABSENT, Vec::new()),
        Ok(meta) if meta.is_file() && meta.len() <= MAX_FILE_BYTES => (
            RECORD_BACKUP,
            fs::read(&path).map_err(|e| format!("read pack skills: {e}"))?,
        ),
        // A link, a folder, an oversized file: not ours to restore.
        _ => return Ok(()),
    };
    crate::safe_filesystem::write_private_regular_file_atomic(
        &backup_dir.join(name),
        &raw,
        backup_dir,
    )
    .map_err(|e| format!("back up pack skills: {e}"))
}

/// Puts `pack-skills.json` back as [`snapshot_record`] saved it. A transaction without a snapshot
/// (made by an earlier version) restores nothing.
///
/// A pack forgotten since (outside any transaction) stays forgotten when the snapshot still
/// records it: an undo of an earlier install must not take that choice back. A pack the snapshot
/// does not record has nothing left to forget.
pub fn restore_record(workspace_root: &Path, backup_dir: &Path) -> Result<(), String> {
    let path = record_path(workspace_root);
    let saved = backup_dir.join(RECORD_BACKUP);
    if crate::path_safety::reject_symlink(&saved, "pack skills backup").is_err() {
        return Err("refusing a symlinked pack skills backup".to_string());
    }
    if saved.is_file() {
        let meta = fs::metadata(&saved)
            .map_err(|_| "cannot inspect the pack skills backup".to_string())?;
        check_trusted_path(&saved, backup_dir, &meta, "the pack skills backup")?;
        let mut raw = fs::read(&saved).map_err(|e| format!("read pack skills backup: {e}"))?;
        if let (Stored::Usable(live), Ok(mut document)) = (
            read_stored(workspace_root),
            serde_json::from_slice::<RecordDocument>(&raw),
        ) {
            let later: Vec<String> = live
                .forgotten
                .into_iter()
                .filter(|pack| {
                    document.packs.contains_key(pack) && !document.forgotten.contains(pack)
                })
                .collect();
            if document.schema_version == SCHEMA_VERSION && !later.is_empty() {
                document.forgotten.extend(later);
                raw = serde_json::to_vec_pretty(&document)
                    .map_err(|error| format!("serialize pack skills: {error}"))?;
            }
        }
        crate::managed_state::ensure_data_folder(workspace_root)?;
        return crate::safe_filesystem::write_regular_file_atomic(&path, &raw, workspace_root)
            .map_err(|e| format!("restore pack skills: {e}"));
    }
    if backup_dir.join(RECORD_ABSENT).is_file() && path.is_file() {
        crate::safe_filesystem::remove_regular_file_no_symlinks(&path, workspace_root)
            .map_err(|e| format!("remove pack skills: {e}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_names_follow_the_contract() {
        for ok in ["a", "0", "hugrverk", "my-pack-2", &"a".repeat(64)] {
            assert!(valid_pack_name(ok), "{ok}");
        }
        for bad in ["", "-a", "A", "a_b", "a.b", ".git", "a b", &"a".repeat(65)] {
            assert!(!valid_pack_name(bad), "{bad}");
        }
    }

    /// A pack cloned with umask 002 is writable by its group: that passes only when the group is
    /// the user's private group (Linux distributions that give every user one), never for a
    /// shared group such as macOS's `staff`, and writable by everyone never passes.
    #[cfg(unix)]
    #[test]
    fn a_pack_writable_by_the_users_private_group_only_is_trusted() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let pack = std::env::temp_dir().join(format!("aw-pack-trust-{nonce}"));
        fs::create_dir_all(&pack).unwrap();
        let check = |mode| {
            fs::set_permissions(&pack, fs::Permissions::from_mode(mode)).unwrap();
            check_trusted(&fs::symlink_metadata(&pack).unwrap(), "a pack folder")
        };
        assert_eq!(check(0o755), Ok(()));
        let group = fs::metadata(&pack).unwrap().gid();
        let private = crate::path_safety::user_private_gid() == Some(group);
        assert_eq!(
            check(0o775).is_ok(),
            private,
            "group {group}, private: {private}"
        );
        let err = check(0o777).expect_err("writable by everyone");
        assert!(
            err.contains("writable by its group or by everyone"),
            "{err}"
        );
        let err = check(0o757).expect_err("writable by everyone");
        assert!(
            err.contains("writable by its group or by everyone"),
            "{err}"
        );
        let _ = fs::remove_dir_all(&pack);
    }
}
