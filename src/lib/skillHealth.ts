import type { HarnessSkillLoads, InstallAgent, SkillLoad, SkillSummary } from "../types";
import { isWarningFlag } from "./skillLoadRows";
import policy from "./skillInvocation.json";

// These are policies of the shipped sources. A personal replacement can have a different policy.
const codexExplicit = new Set(policy.codexExplicit);
const slashExplicit = new Set(policy.slashExplicit);
const onRequest = new Set(policy.onRequest);

export function explicitCommand(agent: InstallAgent, name: string, personal: boolean): string | null {
  if (personal) return null;
  if (agent === "codex" && codexExplicit.has(name)) return `$${name}`;
  if ((agent === "claude" || agent === "cursor" || agent === "grok") && slashExplicit.has(name)) return `/${name}`;
  return null;
}

export function invocation(agent: InstallAgent, name: string, personal: boolean): string {
  if (personal) return "Personal policy";
  const command = explicitCommand(agent, name, personal);
  if (command) return `Explicit · ${command}`;
  if (agent === "antigravity" && name === "grill-me") return "/grill-me is built in. Ask for “Riggverk grill-me” to interview in rounds.";
  if (onRequest.has(name)) return "On request";
  return "Can match a request";
}

/** Counts only source text that the Library already has. A model's actual usage is session-specific. */
export function listingEstimate(agent: InstallAgent, skills: readonly SkillSummary[]) {
  const entries: { name: string; size: number }[] = [];
  let characters = 0;
  let explicit = 0;
  const descriptions = new Map<string, string[]>();
  const missing: string[] = [];
  for (const skill of skills) {
    if (explicitCommand(agent, skill.name, !!skill.packState)) {
      explicit++;
      continue;
    }
    const description = skill.description.trim();
    const size = Array.from(skill.name).length + Array.from(description).length;
    characters += size;
    entries.push({ name: skill.name, size });
    if (!description) missing.push(skill.name);
    else {
      const key = description.toLowerCase().replace(/\s+/g, " ");
      const names = descriptions.get(key) ?? [];
      names.push(skill.name);
      descriptions.set(key, names);
    }
  }
  const largest = entries.sort((a, b) => b.size - a.size).slice(0, 3);
  return { characters, explicit, missing, largest, repeated: [...descriptions.values()].filter(names => names.length > 1) };
}

function matchingOriginal(load: SkillLoad, index: number) {
  const copy = load.copies[index];
  return copy.original && load.copies.some(other => other.owner === "aw" && other.current && other.hash === copy.hash);
}

function partialAntigravity(load: SkillLoad, agent?: InstallAgent) {
  return agent === "antigravity" && !load.copies.some(copy => copy.folder === "antigravity_app");
}

/** A local file is evidence of a candidate, never proof that a session has invoked it. */
export function copyState(load: SkillLoad | undefined, complete: boolean, agent?: InstallAgent) {
  if (!load?.copies.length) return complete ? "Not found" : "Not verified";
  if (load.flags.includes("disabled")) return "Still on disk";
  if (!complete) return "Partial check";
  if (partialAntigravity(load, agent)) {
    if (load.copies.some(c => c.folder === "antigravity_legacy_ide")) {
      return load.copies.length === 1 ? "Legacy IDE only" : "Separate client folders";
    }
    return load.copies.some(c => c.folder === "agents") ? "App and CLI only" : "CLI only";
  }
  if (load.flags.some(isWarningFlag) && needsReview(load, agent)) return load.winner == null ? "Multiple copies" : "Shadowed copy";
  if (load.flags.includes("possible_duplicate")) return "Possible duplicate";
  if (load.copies.some(copy => copy.kept)) return "Kept";
  if (load.copies.some((copy, i) => copy.owner === "foreign" && !matchingOriginal(load, i))) return "Personal file";
  if (load.copies.some((copy, i) => !copy.current && !matchingOriginal(load, i))) return "Different version";
  if (load.copies.length > 1) return "Matching SKILL.md files";
  return "Found";
}

export function needsReview(load: SkillLoad, agent?: InstallAgent): boolean {
  if (partialAntigravity(load, agent)) return true;
  if (load.copies.length === 1 && load.copies[0].owner === "foreign") return false;
  if (load.copies.some((copy, i) => !copy.current && !copy.kept && !matchingOriginal(load, i))) return true;
  return load.flags.some(flag => flag === "possible_duplicate"
    ? load.copies.some(c => c.hash !== load.copies[0].hash)
    : isWarningFlag(flag));
}

export function folderCheck(harness: HarnessSkillLoads | undefined) {
  const complete = !!harness?.folders.length && harness.folders.every(folder => !folder.note);
  const byName = new Map(harness?.skills.map(load => [load.name, load]));
  const disabled = harness?.skills.filter(load => load.flags.includes("disabled")).map(load => load.name) ?? [];
  return { complete, byName, disabled, agent: harness?.harness };
}

/** Counts are for distinct names in global folders. A name can have several copies. */
export function skillInventory(harness: HarnessSkillLoads | undefined, selected: ReadonlySet<string>) {
  const check = folderCheck(harness);
  const remaining = check.disabled.filter(name => !selected.has(name));
  const extra = [...check.byName.values()].filter(load =>
    load.copies.length && !selected.has(load.name) && !load.flags.includes("disabled"),
  ).map(load => load.name);
  return { ...check, ...healthSummary(check, [...selected]), remaining, extra };
}

export function healthSummary(check: ReturnType<typeof folderCheck>, names: readonly string[]) {
  let found = 0;
  let attention = 0;
  for (const name of names) {
    const skill = check.byName.get(name);
    if (!skill?.copies.length) continue;
    found++;
    if (check.complete && needsReview(skill, check.agent)) attention++;
  }
  return { found, attention, missing: check.complete && found < names.length };
}
