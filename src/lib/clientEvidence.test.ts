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
    expect(compare(agent, "diagnose\r\ndiagnose\r\nunknown\r\nprototype")).toEqual({
      installed: 2, discovered: 2, verified: 0, both: ["diagnose"], scanOnly: ["handoff"], clientOnly: ["prototype"],
    });
  });

  it("accepts namespaced entries beside local names without counting unknown names", () => {
    expect(compare("codex", "diagnose\nfigma:figma-use")).toMatchObject({ both: ["diagnose"], discovered: 1, verified: 0 });
    for (const bad of [":name", "a::b", "a:", "a:b/c"]) {
      expect(compare("codex", "diagnose\n" + bad)).toHaveProperty("error");
    }
  });

  it("counts only diagnostic entries for the matching client", () => {
    expect(compare("codex", codex)).toMatchObject({ verified: 2, discovered: 2 });
    expect(compare("claude", claude)).toMatchObject({ verified: 1, discovered: 1, scanOnly: ["handoff"] });
    expect(compare("claude", codex)).toHaveProperty("error");
    expect(compare("opencode", claude)).toHaveProperty("error");
  });

  it("keeps an external skill with the same short name separate from the local skill", () => {
    const list = compare("opencode", "diagnose\nteam:handoff");
    expect(list).toMatchObject({ both: ["diagnose"], scanOnly: ["handoff"], verified: 0 });
    const table = compare("claude", claude + "\n| team:handoff | MCP | ~40 |\n| unknown | Synced | ~40 |");
    expect(table).toMatchObject({ both: ["diagnose"], scanOnly: ["handoff"], verified: 1 });
  });

  it("rejects malformed or oversized input without partial results", () => {
    for (const raw of ["", "unknown", "diagnose\nextra prose", codex.slice(20), codex.replace("/diagnose/", "/other/"),
      codex + "\n### Next", "diagnose\n".repeat(257), codex + " ".repeat(65536)]) {
      expect(compare("codex", raw)).toHaveProperty("error");
    }
    expect(compare("claude", claude.replace("~70", "unknown"))).toHaveProperty("error");
  });
});
