import { describe, expect, it } from "vitest";
import { builtInPacks, optionalSkills } from "./builtInPacks";
import { packSelection } from "./skillPacks";
import catalog from "./skillPackages.json";
import { buildFlowModel } from "./flowModel";
import { buildPlanFlow } from "./planFlow";
import { buildAgentPlan } from "./installPlan";

const names = catalog.flatMap(pack => pack.groups.flatMap(group => group.skills));
const disabled = [...optionalSkills].map(name => ({ name, source: "bundle", installed: false }));
const packs = { folder: "~/packs", packs: [], skills: [], ignored: [] };

describe("shipped pack presets", () => {
  it("keeps grill-me in Base and delegation in the optional orchestration group", () => {
    expect(new Set(names).size).toBe(names.length);
    expect(builtInPacks(names).map(pack => [pack.id, pack.names.length])).toEqual([
      ["base", 9], ["frontend", 4], ["delivery", 5], ["specialist", 16],
    ]);
    const result = packSelection(names, { disabled, named_by: {} }, packs, null);
    expect(result.all).toHaveLength(34);
    expect(result.builtIns.find(pack => pack.id === "specialist")!.groups).toContainEqual({
      label: "Agent Integrity", skills: ["agent-integrity-audit"],
    });
    expect(result.builtIns.find(pack => pack.id === "base")!.names).toContain("grill-me");
    expect(result.standard).toContain("grill-me");
    expect(result.standard).not.toContain("delegate");
    expect(result.all).not.toContain("raise-the-bar");
    expect(result.standard).toHaveLength(25);
    expect(result.saved).toEqual(new Set(result.standard));
    expect([...optionalSkills].sort()).toEqual([
      "adversarial-implementation", "adversarial-review", "adversarial-test", "agent-integrity-audit",
      "delegate", "orchestrate", "retro", "reverse-engineering", "tdd",
    ]);
  });

  it.each(["reverse-engineering", "agent-integrity-audit"])("keeps %s out of Standard and respects earlier saved exclusions", name => {
    const previous = disabled.filter(entry => entry.name !== name);
    const result = packSelection(names, { disabled: previous, named_by: {} }, packs, null);
    expect(result.standard).not.toContain(name);
    expect(result.selected.has(name)).toBe(true);
    expect(result.label).toBe("Custom");
  });

  it("recognizes the new Standard with a retired exclusion and preserves explicit earlier choices", () => {
    const retired = { name: "raise-the-bar", source: "unknown", installed: false };
    const previous = disabled.filter(entry => entry.name !== "delegate");
    const saved = packSelection(names, { disabled: [...disabled, retired], named_by: {} }, packs, null);
    expect(saved.label).toBe("Standard");
    const old = packSelection(names, {
      disabled: [...previous, retired, { ...retired, name: "grill-me", source: "bundle" }], named_by: {},
    }, packs, null);
    expect(old.label).toBe("Custom");
    expect(old.selected.has("delegate")).toBe(true);
    expect(old.selected.has("grill-me")).toBe(false);
  });

  it("distinguishes a custom set of the same size from Base", () => {
    const selection = packSelection(["diagnose", "frontend-design", "browser-qa"], {
      disabled: [{ name: "frontend-design", source: "bundle", installed: false }], named_by: {},
    }, packs, null);
    expect(selection.label).toBe("Custom");
  });

  it("excludes every personal replacement even when several packs are active", () => {
    const choices = ["diagnose", "browser-qa", "release-notes", "delegate", "reverse-engineering", "agent-integrity-audit"]
      .map(name => ({ name, pack: "mine", in_use: true }));
    const result = packSelection(names, { disabled, named_by: {} }, { ...packs, choices }, null);
    expect(result.all).toHaveLength(28);
    expect(result.standard).toHaveLength(22);
    expect(result.builtIns.map(pack => pack.names.length)).toEqual([8, 3, 4, 13]);
  });

  it.each([
    { packs: { ...packs, record_problem: "invalid record" }, disabledSkills: [] },
    { packs: null, disabledSkills: [] },
    { packs, disabledSkills: null },
  ])("omits unverified skill counts from Base and its paths for %j", partial => {
    const flow = buildFlowModel({
      cards: [], personalDocs: null, lastUpdate: null,
      sources: {
        bundledNames: ["diagnose", "browser-qa"], bundledSkills: 2,
        bundledAgents: 3, rulesFiles: [], ...partial,
      },
    });
    expect(flow.sources[0]!.items.map(item => item.key)).toEqual(["agents"]);
    expect(flow.sources[0]!.total).toBe(3);
    expect(flow.offGroup!.edges.length).toBeGreaterThan(0);
    expect(flow.offGroup!.edges.flatMap(edge => edge.items).some(item => item.key === "skills")).toBe(false);
  });

  it("shows packs separately on Overview and combines the real destination totals on review", () => {
    const base = buildFlowModel({
      cards: [], personalDocs: null, lastUpdate: null,
      sources: { bundledNames: names, bundledSkills: 25, disabledSkills: disabled.map(entry => entry.name), bundledAgents: null, rulesFiles: null, packs },
    });
    expect(base.sources.map(source => source.total)).toEqual([9, 4, 5, 7]);
    const plan = buildPlanFlow(buildAgentPlan([]), { base, phase: "review" });
    expect(plan.model.sources.map(source => [source.label, source.total])).toEqual([["Riggverk bundle", 25]]);
  });
});
