import { PRIMARY_AGENTS, type EffectiveSkillLoads, type InstallAgent, type RulesFileSummary } from "../types";
import { edgeId, type FlowModel } from "./flowModel";
import { folderCheck } from "./skillHealth";
import { harnessForSurface, HARNESS_LABELS } from "./harnessInstallation";
import { plural } from "./plural";

export interface ProjectRule {
  path: string;
  characters: number;
  bytes: number;
  lines: number;
  imports_agents: boolean;
}

export interface ProjectScan {
  rules: ProjectRule[];
  skills: { path: string; name: string; characters: number }[];
  matches: { left: number; right: number; opposite: boolean }[];
  more_matches: boolean;
  skipped: string[];
}

type Primary = typeof PRIMARY_AGENTS[number];

// Root conventions only. No parent walk, config overrides, import expansion or activation.
function candidateRules(agent: Primary, { rules, skipped }: ProjectScan) {
  // A skipped higher-priority file is not evidence that a fallback applies.
  const has = (path: string) => rules.some(rule => rule.path === path && rule.characters > 0);
  const claude = ["CLAUDE.md", ".claude/CLAUDE.md", "CLAUDE.local.md"];
  switch (agent) {
    case "codex":
      if (skipped.includes("AGENTS.override.md")) return [];
      return rules.filter(rule => rule.path === (has("AGENTS.override.md") ? "AGENTS.override.md" : "AGENTS.md"));
    case "opencode":
      if (skipped.includes("AGENTS.md")) return [];
      return rules.filter(rule => rule.path === (rules.some(r => r.path === "AGENTS.md") ? "AGENTS.md" : "CLAUDE.md"));
    case "claude": {
      const fallback = !claude.some(path => has(path) || skipped.includes(path));
      return rules.filter(rule => claude.includes(rule.path) || rule.path.startsWith(".claude/rules/")
        || (fallback && ["AGENTS.md", ".claude/AGENTS.md"].includes(rule.path))
        || (rule.path === "AGENTS.md" && rules.some(r => r.path === "CLAUDE.md" && r.imports_agents)));
    }
    case "antigravity":
      return rules.filter(rule => ["AGENTS.md", "GEMINI.md", ".agents/AGENTS.md", ".agents/GEMINI.md"].includes(rule.path)
        || rule.path.startsWith(".agents/rules/") || rule.path.startsWith(".agent/rules/"));
  }
}

const folders: Record<Primary, string[]> = {
  codex: [".agents"],
  claude: [".claude"],
  opencode: [".opencode", ".agents", ".claude"],
  antigravity: [".agents"],
};

export function projectProfiles(scan: ProjectScan, agents: InstallAgent[], globalRules: RulesFileSummary[] | null, loads: EffectiveSkillLoads | null, opencodeMajor?: number | null) {
  return PRIMARY_AGENTS.filter(id => agents.includes(id)).map(id => {
    const rules = candidateRules(id, scan);
    const global = globalRules?.find(file => harnessForSurface(file.surface) === id);
    const files = folderCheck(loads?.harnesses.find(h => h.harness === id));
    const directoryIds = id === "opencode" && opencodeMajor === 2;
    const skills = scan.skills.filter(s => folders[id].some(folder => s.path.startsWith(folder + "/skills/"))).map(skill => {
      // OpenCode 2 identifies project skills by their directory ID.
      const name = directoryIds ? skill.path.split("/")[2] : skill.name;
      return { ...skill, name, copies: files.byName.get(name)?.copies.map(copy => copy.path) ?? [] };
    });
    const names = new Set<string>();
    const duplicates = new Set<string>();
    for (const { name } of skills) {
      if (names.has(name)) duplicates.add(name);
      names.add(name);
    }
    return {
      id, rules, skills, global, duplicates, directoryIds, complete: files.complete,
      globalCount: [...files.byName.values()].filter(skill => skill.copies.length).length,
      overlaps: skills.filter(s => s.copies.length || duplicates.has(s.name)),
      ruleCharacters: rules.reduce((sum, rule) => sum + rule.characters, 0),
      skillCharacters: skills.reduce((sum, skill) => sum + skill.characters, 0),
    };
  });
}

export type ProjectProfile = ReturnType<typeof projectProfiles>[number];

export function projectFlow(scan: ProjectScan, profiles: ProjectProfile[]): FlowModel {
  const globalFiles = (p: ProjectProfile) => (p.global && p.global.layout !== "absent" ? 1 : 0) + p.globalCount;
  const groups = [
    { id: "global", label: "Global setup", total: profiles.reduce((sum, p) => sum + globalFiles(p), 0), count: globalFiles },
    { id: "rules", label: "Project rules", total: scan.rules.length, count: (p: ProjectProfile) => p.rules.length },
    { id: "skills", label: "Project skills", total: scan.skills.length, count: (p: ProjectProfile) => p.skills.length },
  ];
  return {
    offGroup: null,
    sources: groups.map(group => {
      const subtitle = group.id === "global" ? "Last check" : plural(group.total, "file");
      return {
        id: group.id, kind: "pack", label: group.label, items: [], notes: [], state: "ok",
        subtitle, total: group.total, accessibleLabel: `${group.label}, ${subtitle}`,
      };
    }),
    agents: profiles.map(p => {
      const sub = plural(p.rules.length, "rule file") + " · " + plural(p.skills.length, "skill");
      return { id: p.id, label: HARNESS_LABELS[p.id], status: "active", card: null, decision: false,
        state: null, sub, pillText: sub };
    }),
    edges: groups.flatMap(group => profiles.flatMap(p => {
      const total = group.count(p);
      return total ? [{ id: edgeId(group.id, p.id), source: group.id, agent: p.id, total, status: "ok" as const, items: [], glow: false }] : [];
    })),
  };
}
