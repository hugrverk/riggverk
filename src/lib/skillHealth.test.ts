import { describe, expect, it } from "vitest";
import type { HarnessSkillLoads, SkillCopy, SkillLoad, SkillSummary } from "../types";
import { copyState, folderCheck, healthSummary, invocation, listingEstimate, needsReview } from "./skillHealth";
import { packFlow, packSelection } from "./skillPacks";
import packages from "./skillPackages.json";

const skill = (name: string, description = "Review changes"): SkillSummary => ({
  id: name, name, description, path: "", group: "", category: "", risk: "", related: [], targets: [],
});
const first: SkillCopy = { folder: "agents", path: "~/.agents/skills/a", current: true, hash: "one", owner: "aw" };
const second: SkillCopy = { ...first, folder: "claude", path: "~/.claude/skills/a" };
const copy: SkillLoad = { name: "diagnose", copies: [first], winner: 0, flags: [] };
const codex: HarnessSkillLoads = {
  harness: "codex", folders: [{ folder: "agents", path: "~/.agents/skills", exists: true }], skills: [copy],
};

describe("skill health", () => {
  it("matches the explicit-only policy files shipped in the bundle", () => {
    const files = import.meta.glob<string>("../../resources/default-workspace/skills/**/agents/openai.yaml", {
      eager: true, query: "?raw", import: "default",
    });
    const explicit = Object.entries(files).filter(([, text]) => text.includes("allow_implicit_invocation: false"))
      .map(([path]) => path.split("/").slice(-3)[0]).sort();
    const bundled = packages.flatMap(pack => pack.groups.flatMap(group => group.skills));
    expect(explicit.length).toBeGreaterThan(0);
    expect(bundled.filter(name => invocation("codex", name, false).startsWith("Explicit")).sort()).toEqual(explicit);
    expect(invocation("claude", "grill-me", false)).toBe("On request");
    expect(invocation("antigravity", "grill-me", false)).toContain("/grill-me is built in");
    expect(invocation("antigravity", "grill-me", true)).toBe("Personal policy");
    expect(invocation("codex", "grill-me", true)).toBe("Personal policy");
  });

  it("counts source characters once, includes personal replacements and finds repeated descriptions", () => {
    const skills = [skill("grill-me"), skill("a", "🎯"), skill("b", " 🎯 "), skill("c", "")];
    expect(listingEstimate("codex", skills)).toEqual({ characters: 5, explicit: 1, missing: ["c"], repeated: [["a", "b"]] });
    expect(listingEstimate("claude", skills).explicit).toBe(0);
    expect(listingEstimate("codex", [{ ...skill("grill-me"), packState: "active" }]).explicit).toBe(0);
  });

  it("does not turn a partial scan or ambiguous order into a missing file or a proven winner", () => {
    const partial = { ...codex, folders: [{ ...codex.folders[0], note: "skipped" }] };
    expect(healthSummary(folderCheck(partial), ["missing"]).missing).toBe(false);
    expect(copyState(undefined, false)).toBe("Not verified");
    expect(copyState({ ...copy, copies: [first, second], flags: ["shadowed_by_folder_order"] }, false)).toBe("Partial check");
    expect(copyState({ ...copy, flags: ["disabled"] }, true)).toBe("Still on disk");
    expect(copyState({ ...copy, copies: [{ ...first, kept: true }] }, true)).toBe("Kept");
    const own: SkillLoad = { ...copy, copies: [{ ...first, owner: "foreign", current: false }] };
    expect(copyState(own, true)).toBe("Personal file");
    expect(needsReview(own)).toBe(false);
  });

  it("distinguishes a matching original from a changed personal file and labels the Antigravity fallback", () => {
    const imported: SkillLoad = { ...copy, copies: [first, { ...second, owner: "foreign", current: false, original: true }], flags: ["duplicate_identical"] };
    expect(copyState(imported, true)).toBe("Identical copies");
    expect(healthSummary(folderCheck({ ...codex, skills: [imported] }), [copy.name]).attention).toBe(0);
    imported.copies[1].hash = "edited";
    expect(copyState(imported, true)).toBe("Personal file");
    expect(healthSummary(folderCheck({ ...codex, skills: [imported] }), [copy.name]).attention).toBe(1);
    expect(copyState(copy, true, "antigravity")).toBe("App and CLI only");
    expect(healthSummary(folderCheck({ ...codex, harness: "antigravity" }), [copy.name]).attention).toBe(1);
  });

  it("limits map warnings to affected paths and distinguishes missing from conflicting copies", () => {
    const packs = { packs: [], skills: [], ignored: [], folder: "~/packs" };
    const selection = packSelection(["diagnose", "browser-qa"], { disabled: [], named_by: {} }, packs, null);
    const duplicate: SkillLoad = { ...copy, winner: null, copies: [first, second], flags: ["possible_duplicate"] };
    const flow = (load: SkillLoad) => packFlow(selection, packs, { codex: ["~/.agents/skills"] }, {
      harnesses: [{ ...codex, skills: [load] }], foreign_duplicates: [],
    });
    const normal = flow(duplicate);
    expect(normal.agents[0].sub).toBe("1/2 found");
    expect(normal.edges.find(edge => edge.source === "base")?.status).toBe("ok");
    expect(normal.edges.find(edge => edge.source === "frontend")?.status).toBe("ready");
    const conflict = flow({ ...duplicate, copies: [first, { ...second, hash: "two" }] });
    expect(conflict.edges.find(edge => edge.source === "base")?.status).toBe("fix");
    expect(conflict.agents[0].sub).toBe("1 to check");
  });
});
