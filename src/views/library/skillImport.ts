import { IMPORTED_PACK } from "../../lib/packSkills";
import { unifiedLineDiff } from "../../lib/lineDiff";
import type { ImportCandidate, ImportFileChange, ImportFlag, ImportProvenance, SkillImportResult, SkillSummary } from "../../types";

/** Said above the buttons of every import: the import only fills the pack, the Update review decides the rest. */
export const IMPORT_DESTINATION = "Import saves a copy in Library. Review file changes in Update before installing.";

/** The Agent Skills name rule: 1–64 lowercase letters, digits and single dashes, no dash first or last. */
const SPEC_NAME = /^[a-z0-9]+(-[a-z0-9]+)*$/;

/** A candidate that can be ticked: nothing refuses it, and it is not the import already in place. */
export function canImport(candidate: ImportCandidate): boolean {
  return !!candidate.digest && candidate.problems.length === 0 && (candidate.status === "new" || candidate.status === "update");
}

/** Whether a bundled skill is named `name`: an import under it stays behind the bundled skill until "Use mine…". */
export function isBundledName(name: string, skills: readonly SkillSummary[]): boolean {
  return skills.some(skill => skill.packState === undefined && skill.name === name);
}

/** Whether the import named `name` is in use in place of the bundled skill of that name ("Use mine…"). */
export function importInUse(name: string, skills: readonly SkillSummary[]): boolean {
  return skills.some(skill => skill.group === `pack:${IMPORTED_PACK}` && skill.name === name && skill.packState === "active");
}

/**
 * Why `name` cannot be the name `candidate` is imported under, or "". The backend's checks, so a refusal shows before
 * Import: the spec's name rule, no other pack's name, and no other import's (the candidate's own name is the import it
 * updates). A bundled skill's name is allowed. The backend still decides.
 */
export function importNameProblem(name: string, candidate: ImportCandidate, skills: readonly SkillSummary[]): string {
  if (name === "") return "Give the skill a name.";
  if (name.length > 64 || !SPEC_NAME.test(name)) return "Use 1–64 lowercase letters, digits and single dashes, no dash first or last.";
  const taken = skills.find(skill => skill.packState !== undefined && skill.name === name);
  if (!taken) return "";
  if (taken.group !== `pack:${IMPORTED_PACK}`) return `${taken.group} already has a skill named ${name}.`;
  return name === candidate.name ? "" : `An imported skill is already named ${name}. Choose another name.`;
}

/** The status of a candidate in words. */
export function importStatus(candidate: ImportCandidate): string {
  switch (candidate.status) {
    case "new": return candidate.collision === "bundled" ? "new · a bundled skill has this name" : "new";
    case "update": return `update · replaces the import in place (${plural(candidate.changes.length, "file")} changed)`;
    case "unchanged": return "already imported, unchanged";
    case "refused": return "cannot be imported";
  }
}

const FLAG_ORDER: Record<ImportFlag["kind"], number> = { risk: -1, key: 0, shell: 1, openai: 2, executable: 3, binary: 4, unicode: 5 };
const KEY_ORDER = ["allowed-tools", "hooks", "context", "agent", "background", "model"];

/**
 * The flags in the order the dialog lists them: the keys that act without asking (`allowed-tools`, `hooks`, then the
 * keys that change where the skill runs), `!` commands, `agents/openai.yaml`, scripts, binaries, hidden Unicode.
 */
export function orderedFlags(flags: readonly ImportFlag[]): ImportFlag[] {
  const keyRank = (flag: ImportFlag) => (flag.kind === "key" ? KEY_ORDER.indexOf(flag.label) : 0);
  return [...flags].sort((a, b) => FLAG_ORDER[a.kind] - FLAG_ORDER[b.kind] || keyRank(a) - keyRank(b));
}

/** The unified diff of one changed file, for `DiffView`; "" for a binary or oversized file. */
export function changeDiff(change: ImportFileChange): string {
  if (change.before === null && change.after === null) return "";
  return unifiedLineDiff(change.before ?? "", change.after ?? "");
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function plural(count: number, noun: string): string {
  return `${count} ${noun}${count === 1 ? "" : "s"}`;
}

/** The notice after an import. */
export function importDoneText(result: SkillImportResult, skills: readonly SkillSummary[] = []): string {
  const parts = [
    result.imported.length > 0 ? `Imported ${result.imported.join(", ")}` : "",
    result.updated.length > 0 ? `${result.imported.length > 0 ? "updated" : "Updated"} ${result.updated.join(", ")}` : "",
  ].filter(Boolean);
  const shadowed = [...result.imported, ...result.updated].filter(name => isBundledName(name, skills) && !importInUse(name, skills));
  const next = shadowed.length
    ? `Select Use mine for ${shadowed.join(", ")} before updating`
    : "Review installation in Update";
  return `${parts.join(" · ")} · ${next}`;
}

/** Where an imported skill came from, in one line. */
export function provenanceText(provenance: ImportProvenance): string {
  const date = new Date(provenance.imported_at * 1000);
  const day = Number.isNaN(date.getTime()) ? "" : ` on ${date.toISOString().slice(0, 10)}`;
  return `imported from ${provenance.source}${day}`;
}

/**
 * What an import under another name writes: `text` with its one top-level `name:` frontmatter line replaced by
 * `name: <name>` (line ending kept), nothing else changed; null when there is no such line. The same rewrite as the
 * backend's `renamed_skill_md`, which re-derives these bytes from the previewed text at Import and refuses any other.
 */
export function renamedSkillMd(text: string, name: string): string | null {
  const lines = text.match(/[^\n]*\n|[^\n]+$/g) ?? [];
  if (lines[0]?.trimEnd() !== "---") return null;
  for (let index = 1; index < lines.length; index++) {
    const line = lines[index]!;
    const bare = line.replace(/[\r\n]+$/, "");
    if (bare.trimEnd() === "---") return null;
    if (bare.startsWith("name:")) {
      return [...lines.slice(0, index), `name: ${name}${line.slice(bare.length)}`, ...lines.slice(index + 1)].join("");
    }
  }
  return null;
}

export const reviewLabels = {
  blocked: "Blocked",
  missing: "Not scanned",
  review: "Review required",
  clear: "No indicators found",
  same: "Unchanged",
} as const;

export function reviewState(candidate: ImportCandidate): keyof typeof reviewLabels {
  if (candidate.status === "refused" || candidate.problems.length) return "blocked";
  if (!candidate.digest) return "missing";
  if (candidate.status === "unchanged") return "same";
  if (candidate.kind === "github" || candidate.flags.length || candidate.status === "update" || candidate.collision || candidate.omitted.length) return "review";
  return "clear";
}
