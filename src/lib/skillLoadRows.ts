import type { KvItem } from "../ui/Kv";
import type {
  EffectiveSkillLoads,
  ForeignSkillDuplicate,
  HarnessSkillLoads,
  InstallAgent,
  SkillCopy,
  SkillLoad,
  SkillLoadFlag,
  SkillReadFolder,
} from "../types";
import { plural } from "./plural";

/** Flagged names listed under the summary row; the rest is counted as "+N more". */
export const MAX_FLAGGED_ROWS = 5;

/** What the pages need of the load view: the data, or why there is none. */
export interface SkillLoadsView {
  loads: EffectiveSkillLoads | null;
  error: string | null;
}

/**
 * Whether a flag warns of several copies. Matching SKILL.md files only show up in a log or a diagnostic of the harness; a
 * disabled skill is listed on its own.
 */
export function isWarningFlag(flag: SkillLoadFlag): boolean {
  return flag !== "duplicate_identical" && flag !== "disabled";
}

export interface HarnessLoadSummary {
  harness: HarnessSkillLoads;
  /** Skill names the harness loads, the user's own included. */
  names: number;
  /** Names with several copies, all of them the app's: `u` can fix them. */
  flagged: SkillLoad[];
  /** Names with several matching SKILL.md files (OpenCode, Kilo): information only. */
  identical: SkillLoad[];
  /** Names with several copies, some of them the user's: the app cannot fix them. */
  foreign: ForeignSkillDuplicate[];
  /** Names the user disabled that still have a copy here. */
  disabled: SkillLoad[];
}

/** The loads of one harness, or null while there is no data (or the harness is not enabled). */
export function summarizeSkillLoads(
  loads: EffectiveSkillLoads | null | undefined,
  harness: InstallAgent,
): HarnessLoadSummary | null {
  const own = loads?.harnesses.find((candidate) => candidate.harness === harness);
  if (!loads || !own) return null;
  return {
    harness: own,
    names: own.skills.length,
    flagged: own.skills.filter((skill) => skill.flags.some(isWarningFlag) && !skill.flags.includes("foreign_copy")),
    identical: own.skills.filter((skill) => skill.flags.includes("duplicate_identical")),
    foreign: loads.foreign_duplicates.filter((duplicate) => duplicate.harnesses.includes(harness)),
    disabled: own.skills.filter((skill) => skill.flags.includes("disabled")),
  };
}

/** Names that need a look on this harness: the app's duplicates plus the user's own. */
export function skillLoadProblemCount(summary: HarnessLoadSummary | null): number {
  return summary ? summary.flagged.length + summary.foreign.length : 0;
}

function folderPath(harness: HarnessSkillLoads, folder: SkillReadFolder): string {
  return harness.folders.find((candidate) => candidate.folder === folder)?.path ?? folder;
}

/** "~/.agents/skills + ~/.codex/skills": the folders the copies of one name are in. */
function copyFolders(harness: HarnessSkillLoads, copies: readonly { folder: SkillReadFolder }[]): string {
  return [...new Set(copies.map((copy) => folderPath(harness, copy.folder)))].join(" + ");
}

/** What a warning flag means for the harness that reports it. */
function effectOf(flag: SkillLoadFlag): string {
  switch (flag) {
    case "plain_mention_ambiguous": return "plain $name mention is ambiguous";
    case "winner_nondeterministic": return "OpenCode 1.x may load either copy";
    case "precedence_unknown": return "priority depends on the client or version";
    case "possible_duplicate": return "possible duplicate";
    case "shadowed_by_folder_order": return "first folder wins, the others are hidden";
    case "duplicate_identical": return "matching SKILL.md files";
    case "foreign_copy": return "yours, Riggverk cannot fix";
    case "disabled": return "disabled; next Update removes it";
  }
}

/** "3 names with 2 copies", or "2+" when the names do not all have the same number. */
function flaggedSummary(flagged: readonly SkillLoad[]): string {
  const counts = new Set(flagged.map((skill) => skill.copies.length));
  const copies = counts.size === 1 ? `${[...counts][0]}` : "2+";
  return `${plural(flagged.length, "name")} with ${copies} copies`;
}

function summaryRow(summary: HarnessLoadSummary): KvItem {
  const { names, flagged, foreign, identical } = summary;
  const label = "skill loads";
  const partial = summary.harness.folders.some(folder => folder.note);
  if (flagged.length > 0 || foreign.length > 0) {
    const parts = [
      ...(partial ? ["Partial check"] : []),
      ...(flagged.length > 0 ? [flaggedSummary(flagged)] : []),
      // What Cursor does with a duplicate is documented nowhere; say so once, not on every row.
      ...(flagged.some((skill) => skill.flags.includes("possible_duplicate")) ? ["not verified for your Grok Build desktop version"] : []),
      ...(foreign.length > 0 ? [`${plural(foreign.length, "name")} of yours with several copies`] : []),
    ];
    return { label, value: parts.join(" · "), tone: "warn", wrap: true };
  }
  if (partial) return { label, value: `Partial check · ${plural(names, "name")} found`, tone: "dim", wrap: true };
  if (names === 0) return { label, value: "no skills found", tone: "dim" };
  if (identical.length > 0) {
    return { label, value: `${plural(names, "skill")} · ${identical.length} with matching SKILL.md files`, tone: "dim", wrap: true };
  }
  return { label, value: `${plural(names, "skill")}, 1 copy each`, tone: "ok" };
}

function flaggedRow(summary: HarnessLoadSummary, skill: SkillLoad): KvItem {
  const flag = skill.flags.find(isWarningFlag) ?? skill.flags[0]!;
  const where = copyFolders(summary.harness, skill.copies);
  return { label: "", id: `flagged-${skill.name}`, value: `${skill.name} · ${where} · ${effectOf(flag)}`, tone: "warn", wrap: true };
}

/** The user's own copies of a name, which the app cannot fix: all of them kept means the app leaves them alone. */
function foreignEffect(copies: readonly SkillCopy[]): string {
  const foreign = copies.filter((copy) => copy.owner === "foreign");
  return foreign.length > 0 && foreign.every((copy) => copy.kept === true)
    ? "yours (kept), Riggverk leaves it alone"
    : effectOf("foreign_copy");
}

/** A disabled skill still installed: Riggverk's copies go with the next Update, a copy of the user's stays. */
function disabledRow(summary: HarnessLoadSummary, skill: SkillLoad): KvItem {
  const where = copyFolders(summary.harness, skill.copies);
  const managed = skill.copies.filter(copy => copy.owner === "aw").length;
  const effect = managed === 0 ? "disabled · Check the update preview to see which files will be removed"
    : managed === skill.copies.length ? effectOf("disabled")
    : "disabled · Update removes managed copies only, your personal copies stay";
  return { label: "", id: `disabled-${skill.name}`, value: `${skill.name} · ${where} · ${effect}`, tone: "warn", wrap: true };
}

function foreignRow(summary: HarnessLoadSummary, duplicate: ForeignSkillDuplicate): KvItem {
  const own = summary.harness.skills.find((skill) => skill.name === duplicate.name);
  const copies = own?.copies ?? duplicate.copies;
  const where = copyFolders(summary.harness, copies);
  return { label: "", id: `foreign-${duplicate.name}`, value: `${duplicate.name} · ${foreignEffect(copies)} · ${where}`, tone: "warn", wrap: true };
}

/**
 * The `skill loads` rows of a harness page: one summary, then up to five names that need a look and how many
 * more there are. Nothing while the data is still loading; a dim row when it could not be read.
 */
export function skillLoadRows({ loads, error }: SkillLoadsView, harness: InstallAgent): KvItem[] {
  const summary = summarizeSkillLoads(loads, harness);
  if (!summary) return error ? [{ label: "skill loads", value: `not checked: ${error}`, tone: "dim", wrap: true }] : [];
  const problems: KvItem[] = [
    ...summary.flagged.map((skill) => flaggedRow(summary, skill)),
    ...summary.foreign.map((duplicate) => foreignRow(summary, duplicate)),
    ...summary.disabled.map((skill) => disabledRow(summary, skill)),
  ];
  const more = problems.length - MAX_FLAGGED_ROWS;
  return [
    summaryRow(summary),
    ...problems.slice(0, MAX_FLAGGED_ROWS),
    ...(more > 0 ? [{ label: "", id: "flagged-more", value: `+${more} more`, tone: "dim" as const }] : []),
  ];
}

const scanScope: Partial<Record<InstallAgent, string>> = {
  claude: "The global folder scan excludes synced skills, plugins and MCP servers.",
  opencode: "Connected MCP servers can add skills such as team:review outside these folders.",
  kilo: "Shared folders depend on Kilo’s compatibility settings. Organization policy can restrict tool use.",
  cursor: "Local skills can differ from those available to cloud agents and remote sessions.",
  grok: "Folder order does not show priority. Run grok inspect locally to check skills, rules and MCP sources. Check compatibility status too. Disabled entries can still appear.",
};

/** Global skill folders and any limits on what their contents can tell us. */
export function skillReadsRows({ loads }: SkillLoadsView, harness: InstallAgent): KvItem[] {
  const summary = summarizeSkillLoads(loads, harness);
  if (!summary || summary.harness.folders.length === 0) return [];
  const value = summary.harness.folders
    .filter(folder => folder.exists || folder.note || !["antigravity_shared_cli", "antigravity_legacy_ide"].includes(folder.folder))
    .map((folder) => {
      const scope = folder.folder === "antigravity_cli" || folder.folder === "antigravity_shared_cli" ? "CLI only"
        : folder.folder === "antigravity_legacy_ide" ? "Legacy IDE folder"
        : harness === "antigravity" && folder.folder === "agents" ? "App and CLI fallback" : "";
      const note = [scope, folder.note ?? (folder.exists ? "" : "missing")].filter(Boolean).join(" · ");
      return note ? `${folder.path} (${note})` : folder.path;
    })
    .join(", ");
  const rows: KvItem[] = [{ label: "reads", value, wrap: true }];
  const scope = scanScope[harness];
  if (scope) rows.push({ label: "scope", value: scope, tone: "dim", wrap: true });
  return rows;
}
