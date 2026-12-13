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
  it("partitions the shipped catalog and preserves the RC3 default", () => {
    expect(new Set(names).size).toBe(names.length);
    expect(builtInPacks(names).map(pack => [pack.id, pack.names.length])).toEqual([
      ["base", 8], ["frontend", 4], ["delivery", 5], ["specialist", 16],
    ]);
    const result = packSelection(names, { disabled, named_by: {} }, packs, null);
    expect(result.standard).toHaveLength(25);
    expect(result.saved).toEqual(new Set(result.standard));
    expect([...optionalSkills].sort()).toEqual([
      "adversarial-implementation", "adversarial-review", "adversarial-test", "grill-me",
      "orchestrate", "raise-the-bar", "retro", "tdd",
    ]);
  });

  it("distinguishes a custom set of the same size from Base", () => {
    const selection = packSelection(["diagnose", "frontend-design", "browser-qa"], {
      disabled: [{ name: "frontend-design", source: "bundle", installed: false }], named_by: {},
    }, packs, null);
    expect(selection.label).toBe("Custom");
  });

  it("excludes every personal replacement even when several packs are active", () => {
    const choices = ["diagnose", "browser-qa", "release-notes", "delegate"].map(name => ({ name, pack: "mine", in_use: true }));
    const result = packSelection(names, { disabled, named_by: {} }, { ...packs, choices }, null);
    expect(result.all).toHaveLength(29);
    expect(result.standard).toHaveLength(21);
    expect(result.builtIns.map(pack => pack.names.length)).toEqual([7, 3, 4, 15]);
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
    expect(base.sources.map(source => source.total)).toEqual([8, 4, 5, 8]);
    const plan = buildPlanFlow(buildAgentPlan([]), { base, phase: "review" });
    expect(plan.model.sources.map(source => [source.label, source.total])).toEqual([["Riggverk bundle", 25]]);
  });
});
