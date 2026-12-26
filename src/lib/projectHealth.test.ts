import { describe, expect, it } from "vitest";
import { projectFlow, projectProfiles, type ProjectScan } from "./projectHealth";
import { PRIMARY_AGENTS, type EffectiveSkillLoads } from "../types";

const rule = (path: string) => ({ path, bytes: 42, characters: 41, lines: 4, nonempty: true, imports_agents: false });
const scan: ProjectScan = {
  folders: [""],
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
  it("uses the nearest override in its own folder and the full chain for Claude fallback", () => {
    const nested = {
      ...scan, folders: ["", "apps", "apps/web"],
      rules: ["AGENTS.md", "apps/AGENTS.md", "apps/AGENTS.override.md", "apps/web/CLAUDE.md", "apps/web/AGENTS.md"].map(rule),
      skills: [...scan.skills, { path: "apps/web/.agents/skills/alpha/SKILL.md", name: "diagnose", characters: 8 }],
    };
    const [codex, opencode, claude] = projectProfiles(nested, ["codex", "claude", "opencode"], null, loads, 2);
    expect(codex.rules.map(r => r.path)).toEqual(["AGENTS.md", "apps/AGENTS.override.md", "apps/web/AGENTS.md"]);
    expect(codex.levels[1].excluded[0].reason).toContain("apps/AGENTS.override.md");
    expect(codex.overlaps).toHaveLength(2);
    expect(opencode.rules.map(r => r.path)).toEqual(["AGENTS.md", "apps/AGENTS.md", "apps/web/AGENTS.md"]);
    expect(opencode.skills[3].name).toBe("alpha");
    expect(claude.rules.map(r => r.path)).toEqual(["apps/web/CLAUDE.md"]);
    expect(claude.levels[0].excluded[0].reason).toContain("apps/web/CLAUDE.md");
  });

  it("distinguishes empty overrides, unreadable overrides and sibling imports", () => {
    const nested = {
      ...scan, folders: ["", "sub"], skipped: ["sub/AGENTS.override.md"],
      rules: [rule("AGENTS.md"), { ...rule("AGENTS.override.md"), nonempty: false },
        rule("sub/AGENTS.md"), { ...rule("sub/CLAUDE.md"), imports_agents: true }],
    };
    const [codex, claude] = projectProfiles(nested, ["claude", "codex"], null, null);
    expect(codex.rules.map(r => r.path)).toEqual(["AGENTS.md"]);
    expect(codex.levels[1].excluded[0].reason).toContain("Unconfirmed");
    expect(claude.rules.map(r => r.path)).toEqual(["sub/AGENTS.md", "sub/CLAUDE.md"]);
  });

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

  it("only reports OpenCode 2 priority with complete scans and ranks native folders over compatibility copies", () => {
    const global: EffectiveSkillLoads = {
      harnesses: [{ harness: "opencode", folders: [{ folder: "open_code", path: "global", exists: true }],
        skills: [{ name: "alpha", flags: [], winner: 0, copies: [
          { path: "global/alpha", owner: "foreign", folder: "open_code", hash: "a", current: false },
        ] }] }],
      foreign_duplicates: [],
    };
    const native = scan.skills[1];
    const nested = { ...scan, folders: ["", "apps"], skills: [
      ...scan.skills, { ...native, path: "apps/.opencode/skills/alpha/SKILL.md" },
    ] };
    const profile = (s: ProjectScan, major = 2) => projectProfiles(s, ["opencode"], null, global, major)[0];
    expect(profile(nested).priority?.get("alpha")).toBe("apps/.opencode/skills/alpha/SKILL.md");
    expect(profile({ ...nested, skills: [scan.skills[0]] }).priority?.get("alpha")).toBe("global/alpha");
    expect(profile({ ...nested, skipped: [".opencode/skills"] }).priority).toBeNull();
    expect(profile(nested, 1).priority).toBeNull();
    expect(projectProfiles(nested, ["opencode"], null, null, 2)[0].priority).toBeNull();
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
