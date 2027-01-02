import { describe, expect, it } from "vitest";
import type { HarnessSkillLoads, InstallAgent } from "../types";
import { compareClientEvidence } from "./clientEvidence";

const harness: HarnessSkillLoads = {
  harness: "codex", folders: [{ folder: "agents", path: "skills", exists: true }],
  skills: ["diagnose", "handoff"].map(name => ({
    name, copies: [{ folder: "agents", path: name, hash: "one", owner: "aw", current: true }],
    flags: [], winner: 0,
  })),
};
const compare = (agent: InstallAgent, raw: string) =>
  compareClientEvidence(raw, { ...harness, harness: agent }, new Set(["diagnose", "prototype"]));

const codex = "### Available skills\n- diagnose: Check (file: r0/diagnose/SKILL.md)\n- prototype: (file: r0/prototype/SKILL.md)";
const claude = "### Skills\n\n| Skill | Source | Tokens |\n|---|---|---|\n| diagnose | User | ~70 |\n| handoff | Built-in | < 20 |";

describe("client evidence", () => {
  it.each(["claude", "codex", "antigravity", "opencode"] as const)("limits %s lists to distinct known discoveries", agent => {
    expect(compare(agent, "diagnose\r\ndiagnose\r\nunknown\r\nprototype")).toMatchObject({
      installed: 2, discovered: 2, globalMatches: 0, outside: 1, scanOnly: ["handoff"], clientOnly: ["prototype"],
    });
  });

  it("accepts namespaced entries beside local names without counting unknown names", () => {
    expect(compare("codex", "diagnose\nfigma:figma-use")).toMatchObject({ discovered: 1, globalMatches: 0 });
    for (const bad of [":name", "a::b", "a:", "a:b/c"]) {
      expect(compare("codex", "diagnose\n" + bad)).toHaveProperty("error");
    }
  });

  it("counts only diagnostic entries for the matching client", () => {
    expect(compare("codex", codex)).toMatchObject({ globalMatches: 0, discovered: 2 });
    expect(compare("claude", claude)).toMatchObject({ globalMatches: 1, discovered: 1, scanOnly: ["handoff"] });
    expect(compare("claude", codex)).toHaveProperty("error");
    expect(compare("opencode", claude)).toHaveProperty("error");
  });

  it("keeps an external skill with the same short name separate from the local skill", () => {
    const list = compare("opencode", "diagnose\nteam:handoff");
    expect(list).toMatchObject({ scanOnly: ["handoff"], globalMatches: 0 });
    const table = compare("claude", claude + "\n| team:handoff | MCP | ~40 |\n| unknown | Synced | ~40 |");
    expect(table).toMatchObject({ scanOnly: ["handoff"], globalMatches: 1 });
  });

  it("returns zero matches without returning unknown names, sources, paths or pasted descriptions", () => {
    const raw = "### Available skills\n- unseen: private text (file: r9/unseen/SKILL.md)";
    const result = compare("codex", raw);
    expect(result).toMatchObject({ outside: 1, discovered: 0, globalMatches: 0, matches: [], scanOnly: ["diagnose", "handoff"] });
    expect(JSON.stringify(result)).not.toMatch(/unseen|private text|r9/);
    const unknown = compare("claude", "### Skills\n| diagnose | nonstandard | ~60 |");
    expect(JSON.stringify(unknown)).not.toContain("nonstandard");
  });

  it.each(["Project", "MCP", "Synced", "Plugin"])("never treats a %s row as a global match", source => {
    const result = compare("claude", claude.replace("User", source));
    expect(result).toMatchObject({ globalMatches: 0, external: 1, matches: [
      { name: "diagnose", collision: true, observations: [{ source }] },
    ] });
  });

  it("deduplicates names but keeps distinct sources and description evidence", () => {
    const result = compareClientEvidence(claude + "\n| diagnose | MCP | < 20 |\n| diagnose | User | ~70 |",
      { ...harness, harness: "claude" }, new Set(), [{ name: "diagnose", description: "A short description" }]);
    expect(result).toMatchObject({ globalMatches: 1, external: 1, discovered: 1, matches: [
      { collision: true, observations: [
        { source: "Global", description: "Likely full" }, { source: "MCP", description: "Name only" },
      ] },
    ] });
  });

  it("reports repeated Codex paths once and flags different paths without echoing either", () => {
    const row = "- diagnose: (file: r8/diagnose/SKILL.md)";
    const twice = "### Available skills\n" + row + "\n" + row;
    expect(compare("codex", twice)).toMatchObject({ collisions: 0, discovered: 1 });
    const result = compare("codex", twice + "\n" + row.replace("r8", "r9"));
    expect(result).toMatchObject({ collisions: 1, discovered: 1, globalMatches: 0 });
    expect(JSON.stringify(result)).not.toMatch(/r8|r9|SKILL.md/);
  });

  it("accepts a table of only built-ins without mistaking them for local skills", () => {
    expect(compare("claude", "### Skills\n| diagnose | Built-in | ~70 |"))
      .toMatchObject({ discovered: 0, globalMatches: 0, outside: 0 });
  });

  it("compares Codex paths and descriptions without retaining them", () => {
    for (const [listed, description] of [["Check files", "Full"], ["Check", "Shortened"], ["", "Name only"], ["Other", "Different"]]) {
      const row = "- diagnose: " + (listed ? listed + " " : "") + "(file: diagnose/SKILL.md)";
      const scan = { ...harness, skills: [{ ...harness.skills[0], copies: [{ ...harness.skills[0].copies[0], path: "skills/diagnose" }] }] };
      const result = compareClientEvidence("### Available skills\n" + row.replace("file: ", "file: skills/"), scan,
        new Set(), [{ name: "diagnose", description: "Check files" }]);
      expect(result).toMatchObject({ globalMatches: 1, matches: [{ observations: [{ source: "Global", description }] }] });
      expect(JSON.stringify(result)).not.toMatch(/SKILL.md|Check files/);
    }
  });

  it.each([
    ["codex", "retro"], ["codex", "reverse-engineering"], ["claude", "reverse-engineering"],
    ["cursor", "reverse-engineering"], ["grok", "reverse-engineering"],
    ["codex", "agent-integrity-audit"], ["claude", "agent-integrity-audit"],
    ["cursor", "agent-integrity-audit"], ["grok", "agent-integrity-audit"],
  ] as const)("only excuses absent %s skill %s for a current bundled explicit-only copy", (agent, name) => {
    const scan = { ...harness, harness: agent, skills: [{ ...harness.skills[0], name }] };
    const catalog = [{ name, description: "Review" }];
    expect(compareClientEvidence("unknown", scan, new Set([name]), catalog)).toMatchObject({ expected: [name], scanOnly: [] });
    expect(compareClientEvidence("unknown", scan, new Set([name]), [{ ...catalog[0], packState: "active" }]))
      .toMatchObject({ expected: [], scanOnly: [name] });
    expect(compareClientEvidence("unknown", { ...scan, harness: "opencode" }, new Set([name]), catalog))
      .toMatchObject({ expected: [], scanOnly: [name] });
  });

  it("rejects malformed or oversized input without partial results", () => {
    for (const raw of ["", "### Skills", "### Available skills", "diagnose\nextra prose", codex.slice(20), codex.replace("/diagnose/", "/other/"),
      codex + "\n### Next", "diagnose\n".repeat(257), codex + " ".repeat(65536)]) {
      expect(compare("codex", raw)).toHaveProperty("error");
    }
    expect(compare("claude", claude.replace("~70", "unknown"))).toHaveProperty("error");
  });
});
