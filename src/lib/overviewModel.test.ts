import { describe, expect, it } from "vitest";
import type { OverviewId } from "../hooks/useInstallationOverview";
import { installationStatus, overviewOf, postureOf, surfaceStatus } from "../test/pageFixtures";
import type { AppSettings, InstallAgent, InstallationStatus, SurfaceInstallationStatus } from "../types";
import { disabledHarnesses, listText, overviewSummaryModel, worthALook } from "./overviewModel";

const SETTINGS: Pick<AppSettings, "enabled_target_ids" | "enabled_harness_ids"> = {
  enabled_harness_ids: ["codex", "claude", "cursor"],
  enabled_target_ids: ["codex_rules", "codex_agents", "claude_rules", "claude_agents", "cursor_setup"],
};
const HARNESSES: InstallAgent[] = ["codex", "claude", "cursor"];

const WORKSPACE = installationStatus("current", [surfaceStatus("workspace_bundle", "current")]);
const rulesConflict: InstallationStatus = installationStatus("conflict", [
  {
    ...surfaceStatus("claude_rules", "conflict"),
    rules: { layout: "legacy", refinement_lines: 0, user_managed: false, conflict_reason: "legacy_diverged" },
  },
  surfaceStatus("claude_agents", "current"),
  surfaceStatus("skills", "current"),
]);

function summaryFor(statuses: Partial<Record<OverviewId, InstallationStatus | null>>, overrides: { dataFolderOk?: boolean; error?: string | null } = {}) {
  return overviewSummaryModel({
    overview: overviewOf(statuses),
    settings: SETTINGS,
    enabledHarnessIds: HARNESSES,
    dataFolderOk: overrides.dataFolderOk ?? true,
    diagnostics: { error: overrides.error ?? null },
  });
}

describe("overviewSummaryModel headline and counts", () => {
  it("counts a current off target with a note as not managed", () => {
    const overview = overviewOf({ cursor: installationStatus("current", [surfaceStatus("cursor_mcp", "current", "off · values stay")]) });
    const settings = { ...SETTINGS, enabled_target_ids: SETTINGS.enabled_target_ids.filter(id => id !== "cursor_setup") };
    const summary = overviewSummaryModel({ overview, settings, enabledHarnessIds: ["cursor"], dataFolderOk: true, diagnostics: { error: null } });
    expect(summary.cards[0]!.rows.find(row => row.surface === "cursor_mcp")!.state).toBe("off");
    expect(summary.counts.ok).toBe(0);
  });

  it("keeps current on, off without detail, and pending rows unchanged", () => {
    const build = (enabled: boolean, state: "current" | "update_available", detail: string) => {
      const overview = overviewOf({ cursor: installationStatus(state, [surfaceStatus("cursor_mcp", state, detail)]) });
      const settings = { ...SETTINGS, enabled_target_ids: enabled ? SETTINGS.enabled_target_ids : SETTINGS.enabled_target_ids.filter(id => id !== "cursor_setup") };
      return overviewSummaryModel({ overview, settings, enabledHarnessIds: ["cursor"], dataFolderOk: true, diagnostics: { error: null } }).cards[0]!.rows.find(row => row.surface === "cursor_mcp")!.state;
    };
    expect(build(true, "current", "a detail")).toBe("ok");
    expect(build(false, "current", "")).toBe("ok");
    expect(build(false, "update_available", "removal and note")).toBe("ready");
  });

  it("says the setup works and counts only the states that are not zero", () => {
    const summary = summaryFor({
      workspace: WORKSPACE,
      codex: installationStatus("current", [surfaceStatus("codex_rules", "current"), surfaceStatus("skills", "current")]),
      claude: rulesConflict,
      cursor: installationStatus("update_available", [surfaceStatus("cursor_agents", "update_available", "2 to update")]),
    });
    expect(summary.headline).toBe("Your setup works.");
    expect(summary.parts.map(part => part.state)).toEqual(expect.arrayContaining(["ok", "ready", "decide"]));
    expect(summary.parts.every(part => part.count > 0)).toBe(true);
    // The shared skills surface counts once, not once per agent.
    expect(summary.counts).toMatchObject({ ok: 4, decide: 1, ready: 1, off: 2 });
  });

  it("says everything is set up when nothing waits for a decision, a fix or an update", () => {
    const current = installationStatus("current", [surfaceStatus("codex_rules", "current"), surfaceStatus("skills", "current")]);
    const summary = summaryFor({
      workspace: WORKSPACE,
      codex: current,
      claude: installationStatus("current", [surfaceStatus("claude_rules", "current"), surfaceStatus("claude_agents", "current"), surfaceStatus("skills", "current")]),
      cursor: installationStatus("current", [surfaceStatus("cursor_agents", "current"), surfaceStatus("skills", "current"), surfaceStatus("cursor_mcp", "current")]),
    });
    expect(summary.headline).toBe("Everything is set up.");
    expect(summary.parts.map(part => part.state)).not.toContain("decide");
    expect(summary.parts.map(part => part.state)).not.toContain("ready");
  });

  it("says nothing is set up yet on a fresh profile, even with an agent setting that is off", () => {
    const fresh = (surfaces: Parameters<typeof surfaceStatus>[0][]) =>
      installationStatus("not_installed", surfaces.map(surface => surfaceStatus(surface, "not_installed")));
    const summary = summaryFor({
      workspace: WORKSPACE,
      codex: fresh(["codex_rules", "codex_agents", "skills"]),
      claude: fresh(["claude_rules", "claude_agents", "skills"]),
      cursor: fresh(["cursor_agents", "skills", "cursor_mcp"]),
    });
    expect(summary.headline).toBe("Nothing is set up yet.");
    // Install wording for the first install; the state stays `ready`.
    expect(summary.parts.find(part => part.state === "ready")).toMatchObject({ count: 7, text: "7 ready to install" });
    const badge = summary.cards.find(card => card.harness === "codex")!.badge;
    expect(badge).toEqual({ state: "ready", text: "Ready to install" });
  });

  it("says nothing is set up yet when only the user's own files wait for a decision", () => {
    const fresh = (surfaces: Parameters<typeof surfaceStatus>[0][]) =>
      installationStatus("not_installed", surfaces.map(surface => surfaceStatus(surface, "not_installed")));
    // An own CLAUDE.md without a Riggverk block, before the first install.
    const ownRules = summaryFor({
      workspace: WORKSPACE,
      codex: fresh(["codex_rules", "codex_agents", "skills"]),
      claude: installationStatus("conflict", [
        { ...surfaceStatus("claude_rules", "conflict"), rules: { layout: "legacy", refinement_lines: 0, user_managed: false, conflict_reason: "legacy_diverged" } },
        surfaceStatus("claude_agents", "not_installed"),
        surfaceStatus("skills", "not_installed"),
      ]),
      cursor: fresh(["cursor_agents", "skills", "cursor_mcp"]),
    });
    expect(ownRules.headline).toBe("Nothing is set up yet.");
    expect(ownRules.counts.decide).toBe(1);
    expect(ownRules.parts.find(part => part.state === "ready")!.text).toMatch(/ready to install/);
    expect(ownRules.cards.find(card => card.harness === "claude")).toMatchObject({ badge: { state: "decide" }, firstInstall: true });

    // An own skill with a bundled name: the shared skills surface has one conflict and the rest to create.
    const ownSkill: SurfaceInstallationStatus = {
      ...surfaceStatus("skills", "update_available", "143 to create, 1 conflicts"),
      files: {
        conflicts: 1,
        kept: 0,
        kept_updates: 0,
        units: [
          {
            key: "skill:claude:tdd",
            kind: "skill",
            name: "tdd",
            folder: "~/.claude/skills",
            wanted: true,
            state: "conflict",
            reason: "unproven",
            bundle_changed: false,
            read_by: ["Claude"],
            files: [{ rel: "SKILL.md", state: "conflict", reason: "unproven", bundle_changed: false }],
            more_files: 0,
          },
        ],
        more: 0,
      },
    };
    const withSkill = (surfaces: Parameters<typeof surfaceStatus>[0][]) =>
      installationStatus("update_available", [...surfaces.map(surface => surfaceStatus(surface, "not_installed")), ownSkill]);
    const skill = summaryFor({
      workspace: WORKSPACE,
      codex: withSkill(["codex_rules", "codex_agents"]),
      claude: withSkill(["claude_rules", "claude_agents"]),
      cursor: withSkill(["cursor_agents", "cursor_mcp"]),
    });
    expect(skill.headline).toBe("Nothing is set up yet.");
    expect(skill.counts.decide).toBe(1);
  });

  it("says the setup works when an installed agent waits for a decision next to one never installed", () => {
    const summary = summaryFor({
      workspace: WORKSPACE,
      codex: installationStatus("not_installed", [surfaceStatus("codex_rules", "not_installed"), surfaceStatus("codex_agents", "not_installed"), surfaceStatus("skills", "current")]),
      claude: rulesConflict,
    });
    expect(summary.headline).toBe("Your setup works.");
    expect(summary.cards.find(card => card.harness === "claude")!.firstInstall).toBe(false);
  });

  it("keeps update wording once something is installed", () => {
    const summary = summaryFor({
      workspace: WORKSPACE,
      codex: installationStatus("update_available", [surfaceStatus("codex_rules", "update_available"), surfaceStatus("codex_agents", "current"), surfaceStatus("skills", "current")]),
    });
    expect(summary.parts.find(part => part.state === "ready")!.text).toMatch(/update/);
    expect(summary.cards.find(card => card.harness === "codex")!.badge).toEqual({ state: "ready", text: "Update ready" });
  });

  it("says Checking while no status has arrived, and names an unusable folder", () => {
    expect(summaryFor({}).headline).toBe("Checking your setup…");
    const unusable = summaryFor({}, { dataFolderOk: false, error: "the folder is a symlink" });
    expect(unusable.headline).toBe("Riggverk can't use its folder.");
    expect(unusable.counts.fix).toBe(1);
    expect(unusable.workspace.subline).toBe("the folder is a symlink");
  });

  it("counts a failed check apart from the states", () => {
    const overview = overviewOf({ workspace: WORKSPACE, codex: null });
    overview.entries.codex = { id: "codex", status: null, loading: false, error: "boom" };
    const summary = overviewSummaryModel({
      overview,
      settings: SETTINGS,
      enabledHarnessIds: HARNESSES,
      dataFolderOk: true,
      diagnostics: { error: null },
    });
    expect(summary.failedChecks).toBe(1);
    expect(summary.cards.find(card => card.harness === "codex")!.rows.every(row => row.state === null)).toBe(true);
  });

  it("does not say everything is set up while a check failed or is still loading", () => {
    const current = (...surfaces: Parameters<typeof surfaceStatus>[0][]) =>
      installationStatus("current", [...surfaces, "skills" as const].map(surface => surfaceStatus(surface, "current")));
    const build = (entry: { status: InstallationStatus | null; loading: boolean; error: string | null }) => {
      const overview = overviewOf({
        workspace: WORKSPACE,
        claude: current("claude_rules", "claude_agents"),
        cursor: current("cursor_agents", "cursor_mcp"),
      });
      overview.entries.codex = { id: "codex", ...entry };
      return overviewSummaryModel({ overview, settings: SETTINGS, enabledHarnessIds: HARNESSES, dataFolderOk: true, diagnostics: { error: null } });
    };
    expect(build({ status: null, loading: false, error: "boom" }).headline).toBe("Some agents could not be checked.");
    expect(build({ status: null, loading: true, error: null }).headline).toBe("Checking your setup…");
    expect(build({ status: current("codex_rules", "codex_agents"), loading: false, error: null }).headline).toBe("Everything is set up.");
  });
});

/** The Overview card of one agent, as the summary builds it. */
function cardFor(
  harness: InstallAgent,
  overview: ReturnType<typeof overviewOf>,
  options: { dataFolderOk?: boolean; runtime?: Parameters<typeof overviewSummaryModel>[0]["runtime"] } = {},
) {
  return overviewSummaryModel({
    overview,
    settings: SETTINGS,
    enabledHarnessIds: [harness],
    dataFolderOk: options.dataFolderOk ?? true,
    diagnostics: { error: null },
    runtime: options.runtime,
  }).cards[0]!;
}

describe("the agent card", () => {
  it("shows the decision in the badge and the urgent row's sentence", () => {
    const card = cardFor("claude", overviewOf({ claude: rulesConflict }));
    expect(card.badge).toEqual({ state: "decide", text: "1 to decide" });
    expect(card.rows.map(row => row.label)).toEqual(["Rules", "Agents", "Skills", "Settings"]);
    expect(card.rows.find(row => row.label === "Rules")).toMatchObject({ state: "decide", text: "needs decision" });
    expect(card.rows.find(row => row.label === "Settings")).toMatchObject({ state: "off", text: "not managed" });
    expect(card.notes).toEqual(["Your file differs from every shipped version"]);
  });

  it("adds a runtime sentence only when the agent reads as up to date and the runtime warns", () => {
    const current = installationStatus("current", [surfaceStatus("claude_rules", "current"), surfaceStatus("claude_agents", "current"), surfaceStatus("skills", "current")]);
    const diverged = {
      harness: "claude" as const,
      health: { off_parts: [], rules_synced: false, agents_synced: true, skills_synced: true } as never,
    };
    const ok = cardFor("claude", overviewOf({ claude: current }), { runtime: { claude: diverged } });
    expect(ok.notes).toEqual(["Runtime check: diverged"]);
    const decided = cardFor("claude", overviewOf({ claude: rulesConflict }), { runtime: { claude: diverged } });
    expect(decided.notes).toEqual(["Your file differs from every shipped version"]);
  });

  it("does not count an agent while the workspace folder is unusable", () => {
    const card = cardFor("codex", overviewOf({}), { dataFolderOk: false });
    expect(card.badge).toBeNull();
    expect(card.notes).toEqual(["Needs the workspace folder"]);
  });
});

describe("worthALook", () => {
  const risky = postureOf("codex", [["codex_approvals_never", "risky"], ["codex_network_on", "risky"], ["config_only", "not_covered"]]);
  const advice = postureOf("claude", [["claude_sandbox_off", "advice"]]);

  it("lists only risky findings of enabled agents, one row each, with the rest counted", () => {
    const look = worthALook({ codex: risky, claude: advice, cursor: postureOf("cursor", [["cursor_sandbox_off", "risky"]]) }, ["codex", "claude"]);
    expect(look.count).toBe(2);
    expect(look.rows).toEqual([{ harness: "codex", label: "Codex", text: "approval_policy is never + 1 more" }]);
  });

  it("is empty without risky findings", () => {
    expect(worthALook({ claude: advice }, ["claude"])).toEqual({ count: 0, rows: [] });
  });
});

describe("small helpers", () => {
  it("lists the agents that are off in sidebar order and writes them out", () => {
    expect(disabledHarnesses(["codex", "claude", "opencode"])).toEqual(["antigravity", "cursor", "copilot", "pi", "kilo", "grok"]);
    expect(listText(["Cursor", "Copilot", "Pi", "Kilo"])).toBe("Cursor, Copilot, Pi and Kilo");
    expect(listText(["Kilo"])).toBe("Kilo");
  });
});
