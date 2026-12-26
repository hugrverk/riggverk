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
  nonempty: boolean;
}

export interface ProjectScan {
  folders: string[];
  rules: ProjectRule[];
  skills: { path: string; name: string; characters: number }[];
  matches: { left_path: string; right_path: string; left: number; right: number; opposite: boolean }[];
  more_matches: boolean;
  skipped: string[];
}

type Primary = typeof PRIMARY_AGENTS[number];

const claudeFiles = ["CLAUDE.md", "CLAUDE.local.md", ".claude/CLAUDE.md"];

function candidateRules(agent: Primary, scan: ProjectScan) {
  const files = new Map(scan.rules.map(rule => [rule.path, rule]));
  const skipped = new Set(scan.skipped);
  const claudePaths = scan.folders.flatMap(dir => claudeFiles.map(name => dir ? dir + "/" + name : name));
  const claudeBlocker = claudePaths.find(path => files.has(path)) ?? claudePaths.find(path => skipped.has(path));
  const seen = new Set<string>();
  // Only rule files on the selected chain contribute. A skipped file cannot prove a fallback.
  return scan.folders.map(folder => {
    const prefix = folder ? folder + "/" : "";
    const rules: ProjectRule[] = [];
    const excluded: { path: string; reason: string }[] = [];
    const include = (name: string) => {
      const file = files.get(prefix + name);
      if (!file || seen.has(file.path)) return;
      seen.add(file.path);
      rules.push(file);
    };
    const fallback = (name: string, blocker: string | undefined) => {
      if (!files.has(prefix + name) || seen.has(prefix + name)) return;
      if (!blocker) include(name);
      else excluded.push({ path: prefix + name, reason: skipped.has(blocker)
        ? "Unconfirmed · could not read " + blocker : "Skipped in favor of " + blocker });
    };
    const includeFolder = (base: string) => {
      const start = prefix + base + "/";
      for (const file of scan.rules) {
        if (file.path.startsWith(start) && !file.path.slice(start.length).includes("/")) include(file.path.slice(prefix.length));
      }
    };
    switch (agent) {
      case "codex": {
        const override = prefix + "AGENTS.override.md";
        const active = files.get(override)?.nonempty;
        if (active) include("AGENTS.override.md");
        else if (files.has(override)) excluded.push({ path: override, reason: "Empty override" });
        fallback("AGENTS.md", active || skipped.has(override) ? override : undefined);
        break;
      }
      case "opencode": {
        const agents = prefix + "AGENTS.md";
        include("AGENTS.md");
        fallback("CLAUDE.md", files.has(agents) || skipped.has(agents) ? agents : undefined);
        break;
      }
      case "claude":
        for (const base of ["", ".claude/"]) {
          const file = base + "CLAUDE.md";
          const imported = files.get(prefix + file)?.imports_agents;
          fallback(base + "AGENTS.md", imported ? undefined : claudeBlocker);
          include(file);
        }
        include("CLAUDE.local.md");
        includeFolder(".claude/rules");
        break;
      case "antigravity":
        ["AGENTS.md", "GEMINI.md", ".agents/AGENTS.md", ".agents/GEMINI.md"].forEach(include);
        includeFolder(".agents/rules");
        includeFolder(".agent/rules");
    }
    return { folder, rules, excluded };
  });
}

const folders: Record<Primary, string[]> = {
  codex: [".agents"],
  claude: [".claude"],
  opencode: [".opencode", ".agents", ".claude"],
  antigravity: [".agents"],
};

// OpenCode 2 registers each kind of folder globally, then from root to working folder.
// Its own global config comes after both compatibility trees.
function openCodePriority(skills: { path: string; name: string; base: string }[], loads: ReturnType<typeof folderCheck>) {
  const paths = new Map<string, string>();
  const order = [["claude", ".claude"], ["agents", ".agents"], ["open_code", ".opencode"]] as const;
  for (const [global, project] of order) {
    for (const skill of loads.byName.values()) {
      const copy = skill.copies.find(c => c.folder === global);
      if (copy) paths.set(skill.name, copy.path);
    }
    for (const skill of skills) if (skill.base === project) paths.set(skill.name, skill.path);
  }
  return paths;
}

export function projectProfiles(scan: ProjectScan, agents: InstallAgent[], globalRules: RulesFileSummary[] | null, loads: EffectiveSkillLoads | null, opencodeMajor?: number | null) {
  return PRIMARY_AGENTS.filter(id => agents.includes(id)).map(id => {
    const levels = candidateRules(id, scan);
    const rules = levels.flatMap(level => level.rules);
    const global = globalRules?.find(file => harnessForSurface(file.surface) === id);
    const files = folderCheck(loads?.harnesses.find(h => h.harness === id));
    const directoryIds = id === "opencode" && opencodeMajor === 2;
    const skills = scan.skills.flatMap(skill => {
      const [base, , directory] = skill.path.split("/").slice(-4);
      if (!folders[id].includes(base)) return [];
      const name = directoryIds ? directory : skill.name;
      return [{ ...skill, name, base, copies: files.byName.get(name)?.copies.map(copy => copy.path) ?? [] }];
    });
    const names = new Set<string>();
    const duplicates = new Set<string>();
    for (const { name } of skills) {
      if (names.has(name)) duplicates.add(name);
      names.add(name);
    }
    return {
      id, levels, rules, skills, global, duplicates, directoryIds, complete: files.complete,
      priority: directoryIds && files.complete && !scan.skipped.length ? openCodePriority(skills, files) : null,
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
