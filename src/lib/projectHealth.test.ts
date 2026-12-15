import { describe, expect, it } from "vitest";
import { projectFlow, projectProfiles, type ProjectScan } from "./projectHealth";
import { PRIMARY_AGENTS, type EffectiveSkillLoads } from "../types";

const rule = (path: string) => ({ path, bytes: 42, characters: 41, lines: 4, imports_agents: false });
const scan: ProjectScan = {
  rules: ["AGENTS.override.md", "AGENTS.md", "CLAUDE.md", "GEMINI.md", ".claude/rules/a.md"].map(rule),
  skills: [
    { path: ".agents/skills/alpha/SKILL.md", name: "diagnose", characters: 36 },
    { path: ".opencode/skills/alpha/SKILL.md", name: "other", characters: 48 },
    { path: ".claude/skills/demo/SKILL.md", name: "demo", characters: 60 },
  ],
  matches: [], more_matches: false, skipped: [],
};
const loads: EffectiveSkillLoads = {
  harnesses: [{
    harness: "codex", folders: [{ folder: "agents", path: "~/.agents/skills", exists: true }],
    skills: [{ name: "diagnose", flags: [], winner: 0, copies: [
      { path: "~/.agents/skills/diagnose", owner: "aw", folder: "agents", hash: "a", current: true },
    ] }],
  }],
  foreign_duplicates: [],
};

describe("project sources", () => {
  it("uses separate rule and skill candidates per client, with no global write targets", () => {
    const profiles = projectProfiles(scan, [...PRIMARY_AGENTS, "cursor"], null, loads, 2);
    expect(profiles.map(p => [p.id, p.rules.map(f => f.path), p.skills.map(s => s.name)])).toEqual([
      ["codex", ["AGENTS.override.md"], ["diagnose"]],
      ["opencode", ["AGENTS.md"], ["alpha", "alpha", "demo"]],
      ["antigravity", ["AGENTS.md", "GEMINI.md"], ["diagnose"]],
      ["claude", ["CLAUDE.md", ".claude/rules/a.md"], ["demo"]],
    ]);
    expect(profiles[0].overlaps[0].copies).toEqual(["~/.agents/skills/diagnose"]);
    expect(profiles[1].duplicates.has("alpha")).toBe(true);
    expect(profiles[2].complete).toBe(false);
    expect(profiles[3].ruleCharacters).toBe(82);
    const model = projectFlow(scan, profiles);
    expect(model.edges.filter(e => e.source === "global").map(e => e.agent)).toEqual(["codex"]);
    expect(model.edges.every(e => e.total > 0)).toBe(true);
  });

  it("matches OpenCode 1 by the declared name and version 2 by directory", () => {
    const global: EffectiveSkillLoads = {
      ...loads, harnesses: [{ ...loads.harnesses[0], harness: "opencode" }],
    };
    const v1 = projectProfiles(scan, ["opencode"], null, global, 1)[0];
    const v2 = projectProfiles(scan, ["opencode"], null, global, 2)[0];
    expect(v1.overlaps.map(s => s.name)).toEqual(["diagnose"]);
    expect(v2.overlaps.map(s => s.name)).toEqual(["alpha", "alpha"]);
    expect(v2.skills[0].copies).toEqual([]);
  });

  it.each([
    ["codex", "AGENTS.override.md", "AGENTS.md"],
    ["opencode", "AGENTS.md", "CLAUDE.md"],
    ["claude", "CLAUDE.md", "AGENTS.md"],
    ["claude", ".claude/CLAUDE.md", "AGENTS.md"],
    ["claude", "CLAUDE.local.md", "AGENTS.md"],
  ] as const)("withholds %s fallback when %s was unreadable", (agent, skipped, fallback) => {
    const partial = { ...scan, rules: [rule(fallback)], skipped: [skipped] };
    const [profile] = projectProfiles(partial, [agent], null, loads);
    expect(profile.rules).toEqual([]);
    expect(projectFlow(partial, [profile]).edges.some(edge => edge.source === "rules")).toBe(false);
  });

  it("only adds the root AGENTS fallback or an explicit import for Claude", () => {
    const profile = (...rules: ProjectScan["rules"]) =>
      projectProfiles({ ...scan, rules }, ["claude"], null, null)[0].rules.map(r => r.path);
    expect(profile(rule("AGENTS.md"))).toEqual(["AGENTS.md"]);
    expect(profile(rule("AGENTS.md"), rule("CLAUDE.md"))).toEqual(["CLAUDE.md"]);
    expect(profile(rule("AGENTS.md"), { ...rule("CLAUDE.md"), imports_agents: true })).toEqual(["AGENTS.md", "CLAUDE.md"]);
    expect(profile(rule("AGENTS.md"), rule("CLAUDE.local.md"))).toEqual(["CLAUDE.local.md"]);
  });
});
