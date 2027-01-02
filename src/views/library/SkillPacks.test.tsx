import { useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import type { PackLibrary, SkillChoices, SkillSummary } from "../../types";
import { optionalSkills } from "../../lib/builtInPacks";
import { installationStatus, overviewOf, skillLoadsOf, surfaceStatus } from "../../test/pageFixtures";
import { packFileStatus, type PackDraft } from "../../lib/skillPacks";
import { SkillPacks } from "./SkillPacks";

afterEach(cleanup);

const optional = [...optionalSkills];
const bundled = ["grill-me", "diagnose", "handoff", ...optional];
const empty: PackLibrary = { packs: [], skills: [], ignored: [], folder: "~/packs" };
const choices: SkillChoices = {
  selection_revision: "original",
  disabled: optional.map(name => ({ name, source: "bundle", installed: false })),
  named_by: { tdd: ["adversarial-test"], orchestrate: ["delegate"] },
  destinations: { codex: ["~/.agents/skills"], opencode: ["~/.agents/skills"], claude: ["~/.claude/skills"] },
};

function Harness({ current = choices, packs = empty, skills }: { current?: SkillChoices; packs?: PackLibrary; skills?: SkillSummary[] }) {
  const [draft, onDraft] = useState<PackDraft | null>(null);
  return <SkillPacks editor={{ bundled, skills, draft, onDraft, onReview: vi.fn(), busy: false }} choices={current} packs={packs} />;
}

describe("Library pack selection", () => {
  it("compares the same personal replacement across presets and tests a budget without saving", () => {
    const packs: PackLibrary = {
      ...empty, packs: [{ name: "mine", state: "ok", reason: "", forgettable: false }],
      skills: [{ id: "pack:mine/grill-me", name: "grill-me", description: "🎯", pack: "mine", state: "active", reason: "", path: "" }],
      choices: [{ name: "grill-me", pack: "mine", in_use: true }],
    };
    const catalog = bundled.map(name => ({ name, id: name, description: "A", path: "", group: "", category: "", risk: "", targets: [], related: [] }));
    const skills: SkillSummary[] = [...catalog, { ...catalog[0], id: "pack:mine/grill-me", description: "🎯", packState: "active" }];
    render(<Harness skills={skills} packs={packs} />);
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    fireEvent.click(screen.getByText("Context health · 26 characters"));
    const budget = screen.getByRole("textbox", { name: /Test budget/ });
    fireEvent.change(budget, { target: { value: "-7" } });
    expect(budget).toHaveAttribute("aria-invalid", "true");
    fireEvent.change(budget, { target: { value: "25" } });
    expect(budget).toHaveAccessibleDescription("1 character over the test budget.");
    expect(screen.queryByRole("button", { name: "Review selection" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^Base only/ }));
    expect(screen.getByText("Draft · -8 characters vs saved")).toBeVisible();
    expect(budget).toHaveAccessibleDescription("7 characters under the test budget.");
    fireEvent.click(screen.getByRole("button", { name: "Discard selection" }));
    expect(budget).toHaveAccessibleDescription("1 character over the test budget.");
    fireEvent.click(screen.getByRole("button", { name: /^Claude,/ }));
    fireEvent.click(screen.getByText("Context health · 26 characters"));
    expect(screen.getByRole("textbox", { name: /Test budget/ })).toHaveValue("");
    expect(screen.getByText(/Check \/doctor/)).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: /^Specialist,/ }));
    fireEvent.click(screen.getByRole("button", { name: "Enable Specialist" }));
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    fireEvent.click(screen.getByText(/^Context health/));
    expect(screen.getByRole("textbox", { name: /Test budget/ })).toHaveValue("25");
  });

  it("does not compute a complete cost for a missing personal replacement", () => {
    const packs = { ...empty, choices: [{ name: "grill-me", pack: "mine", in_use: true }] };
    render(<Harness packs={packs} />);
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    expect(screen.getByText(/Check the replacement for grill-me/)).toBeVisible();
  });

  it("withholds the budget for an installed personal skill whose source is missing", () => {
    const packs: PackLibrary = { ...empty, skills: [{
      id: "pack:away/custom", name: "custom", pack: "away", state: "missing", description: "", path: "", reason: "missing",
    }] };
    const skills = bundled.map(name => ({ name, id: name, description: name, path: "", group: "", category: "", risk: "", targets: [], related: [] }));
    render(<Harness skills={skills} packs={packs} />);
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    expect(screen.getByText(/Context health unavailable.*custom/)).toBeVisible();
    expect(screen.queryByText(/Test budget/)).toBeNull();
  });

  it("withholds the estimate when duplicate sources mask a missing selected name", () => {
    const skills = ["grill-me", "grill-me", "handoff"].map(name => ({
      name, id: name, description: "A", path: "", group: "", category: "", risk: "", targets: [], related: [],
    }));
    render(<Harness skills={skills} />);
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    expect(screen.getByText(/Context health unavailable/)).toBeVisible();
    expect(screen.queryByText(/Listing estimate/)).toBeNull();
  });

  it("keeps actionable results when one client failed or another check returned current", () => {
    const codex = installationStatus("current", [surfaceStatus("skills", "current")]);
    const claude = installationStatus("conflict", [surfaceStatus("skills", "conflict")]);
    expect(packFileStatus(overviewOf({ codex, claude, opencode: null }))).toEqual({ text: "Skill file conflicts", review: true });
    expect(packFileStatus(overviewOf({ codex, opencode: null })).text).toBe("Skill files not verified");
    expect(packFileStatus(overviewOf({})).review).toBe(false);
  });

  it.each([true, false])("shows a disabled replacement still on disk with scan flag %s", flagged => {
    const skillLoads = skillLoadsOf({
      harnesses: [{
        harness: "codex", folders: [{ folder: "agents", path: "~/.agents/skills", exists: true }],
        skills: [{ name: "retro", flags: flagged ? ["disabled"] : [], winner: 0, copies: [
          { folder: "agents", path: "~/.agents/skills/retro", hash: "a", current: true, owner: "aw" },
        ] }],
      }], foreign_duplicates: [],
    });
    const skills = bundled.map(name => ({ name, id: name, description: name, path: "", group: "", category: "", risk: "", targets: [], related: [] }));
    const editor = { bundled, skills, skillLoads, draft: null, onDraft: vi.fn(), onReview: vi.fn(), busy: false };
    const packs = { ...empty, choices: [{ name: "retro", pack: "away", in_use: true }] };
    render(<SkillPacks editor={editor} choices={choices} packs={packs} />);
    fireEvent.click(screen.getByRole("button", { name: "Codex, 1 still on disk" }));
    expect(screen.getByRole("button", { name: "Inspect retro · Still on disk" })).toBeVisible();
    expect(screen.getByText(/^Context health ·/)).toBeVisible();
    expect(screen.queryByText(/Other names on disk/)).toBeNull();
  });

  it("inspects a skill across agents without editing the draft and keeps the filter on return", () => {
    const onDraft = vi.fn();
    const skills = bundled.map(name => ({ name, id: name, description: name, path: "", group: "", category: "", risk: "", targets: [], related: [] }));
    const skillLoads = skillLoadsOf({
      harnesses: [{
        harness: "codex", folders: [{ folder: "agents", path: "~/.agents/skills", exists: true }],
        skills: [{ name: "grill-me", flags: [], winner: 0, copies: [
          { folder: "agents", path: "~/.agents/skills/grill-me", hash: "a", current: true, owner: "aw" },
        ] }],
      }], foreign_duplicates: [],
    });
    const withAntigravity = { ...choices, destinations: { ...choices.destinations, antigravity: ["~/.gemini/config/skills"] } };
    render(<SkillPacks editor={{ bundled, skills, skillLoads, draft: null, onDraft, onReview: vi.fn(), busy: false }} choices={withAntigravity} packs={empty} />);
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    expect(screen.getByText("1 of 3 selected names found in global folders.")).toBeTruthy();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "grill" } });
    fireEvent.click(screen.getByRole("button", { name: "Inspect grill-me · Found" }));
    expect(screen.getByText("Explicit · $grill-me")).toBeTruthy();
    expect(screen.getByText(/\/grill-me is built in.*Riggverk grill-me/)).toBeTruthy();
    expect(screen.getByText("~/.agents/skills/grill-me")).toBeTruthy();
    expect(screen.getAllByText("Not verified")).toHaveLength(3);
    fireEvent.click(screen.getByText("← Codex"));
    expect(screen.getByRole("searchbox")).toHaveValue("grill");
    expect(onDraft).not.toHaveBeenCalled();
  });

  it("stages the three visible workflows, updates active references and discards without saving", () => {
    render(<Harness />);
    expect(screen.getByRole("status")).toHaveTextContent("3 selected");
    expect(screen.queryByText("adversarial-test → tdd")).toBeNull();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "adversarial" } });
    fireEvent.click(screen.getByRole("button", { name: "Enable 3 shown" }));
    expect(screen.getByRole("status")).toHaveTextContent("6 selected");
    expect(screen.getByText("adversarial-test → tdd")).toBeTruthy();
    expect(screen.getAllByRole("switch", { checked: true })).toHaveLength(3);
    fireEvent.click(screen.getByRole("button", { name: "Discard selection" }));
    expect(screen.getByRole("status")).toHaveTextContent("3 selected");
    expect(screen.queryByRole("button", { name: "Review selection" })).toBeNull();
  });

  it("leaves an existing selection intact and excludes the personal tdd from both presets", () => {
    const packs: PackLibrary = {
      ...empty, packs: [{ name: "mine", state: "ok", reason: "", forgettable: false }],
      skills: [{ id: "pack:mine/tdd", name: "tdd", description: "", pack: "mine", state: "active", reason: "", path: "" }],
      choices: [{ name: "tdd", pack: "mine", in_use: true }],
    };
    render(<Harness current={{...choices, disabled: []}} packs={packs} />);
    expect(screen.getByRole("status")).toHaveTextContent(`${bundled.length} selected`);
    expect(screen.queryByRole("switch", { name: "Test-first" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: /^Base only/ }));
    expect(screen.getByRole("status")).toHaveTextContent("3 selected");
    expect(screen.getByRole("status")).toHaveTextContent(`${optional.length} pending`);
    fireEvent.click(screen.getByRole("button", { name: /^All bundled/ }));
    expect(screen.queryByRole("button", { name: "Review selection" })).toBeNull();
    expect(screen.getByRole("status")).toHaveTextContent(`${bundled.length} selected`);
  });

  it("preserves Standard across packs and supports toggling a single package", () => {
    render(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: /^Base only/ }));
    expect(screen.getByRole("status")).toHaveTextContent("2 selected");
    expect(screen.getByRole("button", { name: /^Base only/, pressed: true })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /^Standard/ }));
    expect(screen.getByRole("button", { name: /^Standard/, pressed: true })).toBeTruthy();
    expect(screen.getByRole("status")).toHaveTextContent("Skill files not verified");
    fireEvent.click(screen.getByRole("switch", { name: "Agent Integrity", checked: false }));
    expect(screen.getByRole("status")).toHaveTextContent("4 selected · 1 pending");
    fireEvent.click(screen.getByRole("button", { name: "Enable Specialist" }));
    expect(screen.getByRole("status")).toHaveTextContent(`${bundled.length} selected`);
    fireEvent.click(screen.getByRole("button", { name: "Disable Specialist" }));
    expect(screen.getByRole("status")).toHaveTextContent("2 selected");
  });

  it("offers a second review for saved choices until skill files are current, independent of rule changes", () => {
    const onPreviewFiles = vi.fn();
    const onReview = vi.fn();
    const editor = { bundled, draft: null, onDraft: vi.fn(), onReview, onPreviewFiles, busy: false };
    const view = (state: "update_available" | "conflict" | "current" | "not_installed", loading = false) => {
      const overview = overviewOf({ codex: installationStatus("update_available", [
        surfaceStatus("codex_rules", "update_available"), surfaceStatus("skills", state),
      ]) });
      return <SkillPacks editor={{ ...editor, overview: { ...overview, loading } }} choices={choices} packs={empty} />;
    };
    const { rerender } = render(view("update_available"));
    expect(screen.getByRole("status")).toHaveTextContent("Skill file changes pending");
    fireEvent.click(screen.getByRole("button", { name: "Review file changes" }));
    expect(onPreviewFiles).toHaveBeenCalledOnce();
    expect(onReview).not.toHaveBeenCalled();
    rerender(view("update_available", true));
    expect(screen.queryByText("Review file changes")).toBeNull();
    rerender(view("current"));
    expect(screen.getByRole("status")).toHaveTextContent("Managed skill files up to date");
    expect(screen.queryByText("Review file changes")).toBeNull();
    rerender(view("not_installed"));
    expect(screen.getByRole("status")).toHaveTextContent("Skills not installed");
    rerender(view("conflict"));
    expect(screen.getByRole("status")).toHaveTextContent("Skill file conflicts");
    expect(screen.getByText("Review file changes")).toBeTruthy();
  });

  it("does not claim that a client without a destination receives the selected skills", () => {
    render(<Harness current={{ ...choices, destinations: { codex: [], claude: ["~/.claude/skills"] } }} />);
    fireEvent.click(screen.getByRole("button", { name: /^Codex,/ }));
    expect(screen.getByText("No shared skill folder reaches this agent.")).toBeTruthy();
    expect(screen.queryAllByText(/→$/)).toHaveLength(0);
  });

  it("explains shared destinations and blocks a draft whose revision has changed", () => {
    const { rerender } = render(<Harness />);
    fireEvent.click(screen.getByRole("switch", { name: "Adversarial" }));
    fireEvent.click(screen.getByRole("button", { name: /^OpenCode,/ }));
    expect(screen.getByText("~/.agents/skills")).toBeTruthy();
    expect(screen.getByText(/3 agents · 2 skill folders/)).toBeTruthy();
    rerender(<Harness current={{ ...choices, selection_revision: "other" }} />);
    expect(screen.getByText(/Skill sources or choices changed/)).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Review selection" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Discard selection" }));
    expect(screen.getByRole("status")).toHaveTextContent("3 selected");
  });
});
