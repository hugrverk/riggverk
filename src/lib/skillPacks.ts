import groups from "./specialist.json";
import { bundledToggle } from "./bundledSkills";
import { BASE_SOURCE_ID, edgeId, packSourceId, type FlowAgent, type FlowModel, type FlowSource } from "./flowModel";
import { HARNESS_LABELS, HARNESS_NAV_ORDER } from "./harnessInstallation";
import type { InstallAgent, PackLibrary, SkillChoices } from "../types";

export const SPECIALIST = "specialist";
export const specialistGroups = Object.entries(groups);
const specialistNames = new Set(Object.values(groups).flat());

export interface PackDraft {
  revision: string;
  enable: string[];
  disable: string[];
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
  const toggle = bundledToggle(bundled, [...disabled], packs);
  const saved = new Set(toggle.enabled);
  const selected = new Set(saved);
  for (const name of draft?.enable ?? []) selected.add(name);
  for (const name of draft?.disable ?? []) selected.delete(name);
  const base = toggle.names.filter(n => !specialistNames.has(n));
  const specialist = toggle.names.filter(n => specialistNames.has(n));
  const personal = packs.skills.filter(s => s.state === "active" && !disabled.has(s.name));
  const effective = new Set([...selected, ...personal.map(s => s.name)]);
  const references = Object.entries(choices.named_by).flatMap(([name, by]) => {
    if (effective.has(name) || !toggle.names.includes(name)) return [];
    const active = by.filter(other => effective.has(other));
    return active.length ? [active.join(", ") + " → " + name] : [];
  });
  return { saved, selected, base, specialist, personal, references };
}

/** A selection is intent, not the result of a runtime health check. */
export function packFlow(selection: ReturnType<typeof packSelection>, packs: PackLibrary, destinations: NonNullable<SkillChoices["destinations"]>): FlowModel {
  const { base, specialist, personal, saved, selected } = selection;
  const builtIn = (id: string, label: string, names: string[]): FlowSource => {
    const total = names.filter(n => selected.has(n)).length;
    return {
      id, label, kind: id === BASE_SOURCE_ID ? "base" : "pack", items: [], total, notes: [], state: "ok",
      subtitle: total + " of " + names.length + " selected",
    };
  };
  const sources: FlowSource[] = [builtIn(BASE_SOURCE_ID, "Riggverk Base", base), builtIn(SPECIALIST, "Specialist", specialist)];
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
    const sub = served ? (selected.size + personal.length) + " selected" : "No destination";
    return { id, label: HARNESS_LABELS[id], status: served ? "active" : "missing", state: served ? "ok" : null,
      decision: false, sub, pillText: sub, card: null };
  });
  const edges: FlowModel["edges"] = [];
  for (const source of sources) {
    const names = source.id === SPECIALIST ? specialist : source.id === BASE_SOURCE_ID ? base : [];
    const changed = names.some(n => selected.has(n) !== saved.has(n));
    for (const agent of agents) {
      const status = agent.status !== "active" ? "ghost" : source.state === "fix" ? "fix" : changed ? "ready" : source.total ? "ok" : "ghost";
      edges.push({ id: edgeId(source.id, agent.id), source: source.id, agent: agent.id, total: source.total, items: [], status, glow: false });
    }
  }
  return { sources, agents, edges, offGroup: null };
}
