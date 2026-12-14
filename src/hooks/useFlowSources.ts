import { useEffect, useMemo, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import type { FlowSourceData } from "../lib/flowModel";
import type { AgentMetadataListResponse, PackLibrary, RulesFileSummary, SkillChoices, SkillSummary } from "../types";

const NONE: FlowSourceData = { bundledSkills: null, bundledAgents: null, rulesFiles: null, packs: null };

function isPackLibrary(value: unknown): value is PackLibrary {
  const library = value as PackLibrary | null;
  return !!library && typeof library === "object" && Array.isArray(library.packs) && Array.isArray(library.skills);
}

function isRulesFiles(value: unknown): value is RulesFileSummary[] {
  return Array.isArray(value) && value.every(file => !!file && typeof file === "object" && typeof file.refinement_lines === "number");
}

function isSkillChoices(value: unknown): value is SkillChoices {
  const choices = value as SkillChoices | null;
  return !!choices && typeof choices === "object" && Array.isArray(choices.disabled) && !choices.problem;
}

function hasAgents(value: unknown): value is AgentMetadataListResponse {
  return !!value && typeof value === "object" && Array.isArray((value as AgentMetadataListResponse).agents);
}

async function settled<T>(read: () => Promise<unknown>, accept: (value: unknown) => value is T): Promise<T | null> {
  try {
    const value = await read();
    return accept(value) ? value : null;
  } catch {
    return null;
  }
}

/**
 * What the Overview's flow map counts, from the read commands the Library already uses: the bundled skills and agents
 * (`list_skills`, less the disabled ones of `list_skill_choices`, `list_agent_metadata`), the rules files with their
 * refinement lines (`list_rules_files`) and the skill packs (`list_pack_skills`). Each part fails on its own into null, and the map leaves out a count it does not have.
 * Read when `enabled` turns on and whenever `refreshKey` changes (the same key the last update uses) or the enabled
 * agents and targets change (`scopeKey`). Keep the map stable while loading, but do not
 * describe old results as current. Wait for writes to finish before reading the five sources.
 */
export function useFlowSources({ enabled, busy, refreshKey, scopeKey }: {
  enabled: boolean;
  busy: boolean;
  refreshKey: string | number;
  scopeKey: string;
}) {
  const request = useMemo(() => ({ enabled, busy, refreshKey, scopeKey }), [enabled, busy, refreshKey, scopeKey]);
  const [result, setResult] = useState<{ request: typeof request; data: FlowSourceData; choices: SkillChoices | null } | null>(null);

  useEffect(() => {
    if (!request.enabled) {
      setResult(null);
      return;
    }
    if (request.busy) return;
    let active = true;
    void Promise.all([
      settled(() => invoke<SkillSummary[]>("list_skills"), (value): value is SkillSummary[] => Array.isArray(value)),
      settled(() => invoke<AgentMetadataListResponse>("list_agent_metadata"), hasAgents),
      settled(() => invoke<RulesFileSummary[]>("list_rules_files"), isRulesFiles),
      settled(() => invoke<PackLibrary>("list_pack_skills"), isPackLibrary),
      settled(() => invoke<SkillChoices>("list_skill_choices", { includeNamedBy: false }), isSkillChoices),
    ]).then(([skills, agents, rulesFiles, packs, choices]) => {
      if (!active) return;
      const disabled = new Set(choices?.disabled.map(entry => entry.name) ?? []);
      const data: FlowSourceData = {
        bundledSkills: skills && choices ? skills.filter(skill => !disabled.has(skill.name)).length : null,
        bundledNames: skills ? skills.map(skill => skill.name) : null,
        disabledSkills: choices ? [...disabled] : null,
        bundledAgents: agents ? agents.agents.filter(agent => agent.exists).length : null,
        rulesFiles,
        packs,
      };
      setResult({ request, data, choices });
    });
    return () => { active = false; };
  }, [request]);

  const current = result?.request === request;
  return {
    data: enabled && result ? result.data : NONE,
    choices: current ? result.choices : null,
    pending: enabled && !current,
  };
}
