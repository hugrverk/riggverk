import { packPresets } from "./builtInPacks";
import { bundledToggle } from "./bundledSkills";
import { folderCheck, healthSummary } from "./skillHealth";
import { BASE_SOURCE_ID, edgeId, packSourceId, type FlowAgent, type FlowModel, type FlowSource } from "./flowModel";
import { HARNESS_LABELS, HARNESS_NAV_ORDER } from "./harnessInstallation";
import type { InstallationOverview } from "../hooks/useInstallationOverview";
import type { EffectiveSkillLoads, InstallAgent, PackLibrary, SkillChoices } from "../types";

export const SPECIALIST = "specialist";
export interface PackDraft {
  revision: string;
  enable: string[];
  disable: string[];
}

/** Skills are one shared surface. A rules update must not turn a saved pack into a pending update. */
export function packFileStatus(overview: InstallationOverview | undefined) {
  if (overview?.loading) return { text: "Checking skill files…", review: false };
  const rows = Object.values(overview?.entries ?? {})
    .filter(entry => entry.id !== "workspace")
    .map(entry => entry.status?.surfaces.find(row => row.surface === "skills"));
  if (rows.some(row => row?.state === "conflict" || row?.files?.conflicts)) return { text: "Skill file conflicts", review: true };
  if (rows.some(row => row?.state === "update_available")) return { text: "Skill file changes pending", review: true };
  if (rows.some(row => row?.state === "not_installed")) return { text: "Skills not installed", review: true };
  if (!rows.length || rows.some(row => !row || row.state === "unavailable")) {
    return { text: "Skill files not verified", review: false };
  }
  if (rows.some(row => row?.files?.kept)) return { text: "Personal edits kept", review: false };
  return { text: rows.every(row => row?.empty) ? "No skill files needed" : "Managed skill files up to date", review: false };
}

/** Deltas only. A change to a shipped group never resets choices outside that group. */
export function editSelection(selected: Set<string>, saved: Set<string>, names: string[], revision: string): PackDraft | null {
  const next = new Set(selected);
  const on = !names.every(name => selected.has(name));
  for (const name of names) {
    if (on) next.add(name);
    else next.delete(name);
  }
  const enable = [...next].filter(n => !saved.has(n));
  const disable = [...saved].filter(n => !next.has(n));
  return enable.length || disable.length ? { enable, disable, revision } : null;
}

export function packSelection(bundled: string[], choices: SkillChoices, packs: PackLibrary, draft: PackDraft | null) {
  const disabled = new Set(choices.disabled.map(entry => entry.name));
  // The backend marks installed personal copies as missing when their source cannot be read.
  const held = packs.choices?.find(choice => choice.in_use && !disabled.has(choice.name) && !packs.skills.some(skill =>
    skill.name === choice.name && skill.pack === choice.pack && skill.state === "active",
  )) ?? packs.skills.find(skill => skill.state === "missing" && !disabled.has(skill.name));
  const toggle = bundledToggle(bundled, [...disabled], packs);
  const saved = new Set(toggle.enabled);
  const selected = new Set(saved);
  for (const name of draft?.enable ?? []) selected.add(name);
  for (const name of draft?.disable ?? []) selected.delete(name);
  const presets = packPresets(toggle.names, selected);
  const personal = packs.skills.filter(s => s.state === "active" && !disabled.has(s.name));
  const effective = new Set([...selected, ...personal.map(s => s.name)]);
  const references = Object.entries(choices.named_by).flatMap(([name, by]) => {
    if (effective.has(name) || !toggle.names.includes(name)) return [];
    const active = by.filter(other => effective.has(other));
    return active.length ? [active.join(", ") + " → " + name] : [];
  });
  return { saved, held, disabled, selected, ...presets, all: toggle.names, personal, effective, references };
}

/** A cached scan describes files. The saved choices, independent of any draft, decide which are disabled. */
export function withSavedChoices(loads: EffectiveSkillLoads | null, disabled: ReadonlySet<string>): EffectiveSkillLoads | null {
  if (!loads) return null;
  return { ...loads, harnesses: loads.harnesses.map(harness => ({
    ...harness,
    skills: harness.skills.map(skill => {
      const off = disabled.has(skill.name);
      if (off === skill.flags.includes("disabled")) return skill;
      return { ...skill, flags: off ? [...skill.flags, "disabled"] : skill.flags.filter(flag => flag !== "disabled") };
    }),
  })) };
}

/** A selection is intent, not the result of a runtime health check. */
export function packFlow(selection: ReturnType<typeof packSelection>, packs: PackLibrary, destinations: NonNullable<SkillChoices["destinations"]>, loads?: EffectiveSkillLoads | null): FlowModel {
  const { builtIns, personal, saved, selected } = selection;
  const checks = new Map(loads?.harnesses.map(h => [h.harness, folderCheck(h)]));
  const wanted = [...selection.effective];
  const builtIn = (id: string, label: string, names: string[]): FlowSource => {
    const total = names.filter(n => selected.has(n)).length;
    return {
      id, label, kind: id === BASE_SOURCE_ID ? "base" : "pack", items: [], total, notes: [], state: "ok",
      subtitle: total + " of " + names.length + " selected",
    };
  };
  const sources: FlowSource[] = builtIns.map(pack => builtIn(pack.id, pack.label, pack.names));
  for (const pack of packs.packs) {
    const skills = personal.filter(s => s.pack === pack.name);
    const held = packs.skills.filter(s => s.pack === pack.name && (s.state === "missing" || s.state === "error"));
    const reasons = [pack.reason, ...held.map(s => s.reason)].filter(Boolean);
    sources.push({
      id: packSourceId(pack.name), label: pack.name, total: skills.length, kind: "pack", items: [],
      state: pack.state === "ok" && !held.length ? "ok" : "fix", notes: [...new Set(reasons), ...skills.map(s => s.name)],
      subtitle: skills.length + " selected · yours",
    });
  }
  const agents = HARNESS_NAV_ORDER.filter(id => destinations[id] !== undefined).map((id: InstallAgent): FlowAgent => {
    const served = !!destinations[id]?.length;
    const check = checks.get(id);
    const result = check && healthSummary(check, wanted);
    const remaining = check?.disabled.filter(name => !selection.effective.has(name)).length;
    const sub = !served ? "No destination" : !check?.complete || !result ? wanted.length + " selected"
      : result.attention ? result.attention + " to check" : remaining ? remaining + " still on disk" : result.found + "/" + wanted.length + " found";
    const state = !served || !check?.complete ? null : result?.attention ? "fix" : remaining || result?.missing ? "ready" : "ok";
    return { id, label: HARNESS_LABELS[id], status: served ? "active" : "missing", state,
      decision: false, sub, pillText: sub, card: null };
  });
  const edges: FlowModel["edges"] = [];
  for (const source of sources) {
    const builtIn = builtIns.find(pack => pack.id === source.id);
    const names = builtIn?.names ?? packs.skills
      .filter(s => s.state === "active" && packSourceId(s.pack) === source.id).map(s => s.name);
    const changed = builtIn && names.some(n => selected.has(n) !== saved.has(n));
    const members = names.filter(n => selection.effective.has(n));
    for (const agent of agents) {
      const check = checks.get(agent.id);
      const result = check && healthSummary(check, members);
      const remaining = check?.disabled.some(n => names.includes(n) && !selected.has(n));
      const status = agent.status !== "active" || (source.state === "fix" && !source.total) ? "ghost"
        : source.state === "fix" || result?.attention ? "fix"
        : changed || remaining || result?.missing ? "ready" : source.total ? "ok" : "ghost";
      edges.push({ id: edgeId(source.id, agent.id), source: source.id, agent: agent.id, total: source.total, items: [], status, glow: false });
    }
  }
  return { sources, agents, edges, offGroup: null };
}
