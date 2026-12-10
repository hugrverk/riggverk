import { describe, expect, it } from "vitest";
import {
  DEFAULT_ENABLED_HARNESS_IDS,
  DEFAULT_ENABLED_TARGET_IDS,
  enabledSetupSurfaces,
  enabledSurfacesForHarness,
  harnessForSurface,
  harnessForView,
  harnessSurfaceStates,
  HARNESS_LABELS,
  HARNESS_NAV_ORDER,
  HARNESS_SURFACES,
  isLightAgent,
  isSurfaceEnabled,
  requestedSetupSurfaces,
  requestedSurfacesForHarness,
  RETIRING_SURFACES,
  supportTier,
  surfacesNeedingApply,
  TARGET_SURFACES,
  targetIdForSurface,
  targetIdsForSurface,
  type SetupTargetId,
} from "./harnessInstallation";
import {
  BEST_EFFORT_AGENTS,
  CENTRAL_AGENTS,
  INSTALL_AGENTS,
  LIGHT_AGENTS,
  PRIMARY_AGENTS,
  type AppSettings,
  type SetupPlan,
  type SetupSurfaceId,
} from "../types";

type EnabledSettings = Pick<AppSettings, "enabled_target_ids" | "enabled_harness_ids">;

/** Backend defaults: the four central harnesses, every target except codex_config, claude_config and the MCP targets of Kilo, Antigravity and Grok. */
function defaults(overrides: Partial<EnabledSettings> = {}): EnabledSettings {
  return {
    enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS],
    enabled_harness_ids: [...DEFAULT_ENABLED_HARNESS_IDS],
    ...overrides,
  };
}

const ALL_SURFACES: SetupSurfaceId[] = [
  ...new Set<SetupSurfaceId>(["workspace_bundle", ...INSTALL_AGENTS.flatMap((harness) => HARNESS_SURFACES[harness])]),
];

/** The rules and MCP surfaces of the light tier, which only an enabled light harness offers. */
const LIGHT_SURFACES: SetupSurfaceId[] = [
  "copilot_rules",
  "pi_rules",
  "kilo_rules",
  "copilot_mcp",
  "pi_mcp",
  "kilo_mcp",
  "antigravity_rules",
  "antigravity_mcp",
  "grok_mcp",
];

describe("harnessInstallation", () => {
  it("maps each harness to setup surfaces", () => {
    expect(HARNESS_SURFACES.codex).toContain("skills");
    expect(HARNESS_SURFACES.opencode).toContain("open_code_rules");
    expect(HARNESS_SURFACES.claude).toContain("claude_agents");
    expect(HARNESS_SURFACES.cursor).toContain("cursor_mcp");
  });

  it("lists the one skills surface on every harness page, and it belongs to none of them", () => {
    for (const harness of INSTALL_AGENTS) {
      expect(HARNESS_SURFACES[harness].filter((surface) => surface === "skills")).toHaveLength(1);
    }
    expect(harnessForSurface("skills")).toBeNull();
    expect(harnessForSurface("workspace_bundle")).toBeNull();
    expect(harnessForSurface("codex_rules")).toBe("codex");
  });

  it("includes remove surfaces when planning updates", () => {
    const plan: SetupPlan = {
      operations: [
        { surface: "skills", kind: "remove", summary: "stale" },
        { surface: "codex_rules", kind: "no_change", summary: "synced" },
      ],
      synced: [],
      conflicts: [],
      manual_steps: [],
      summary: "1 pending",
      has_pending_changes: true,
      is_blocked: false,
    };
    expect(surfacesNeedingApply(plan)).toEqual(["skills"]);
  });
});

describe("target to surface mapping", () => {
  it("mirrors the backend target table", () => {
    expect(TARGET_SURFACES).toEqual({
      codex_rules: ["codex_rules"],
      codex_agents: ["codex_agents"],
      codex_config: ["codex_config"],
      opencode_rules: ["open_code_rules"],
      opencode_agents: ["open_code_agents"],
      opencode_config: ["open_code_config"],
      claude_rules: ["claude_rules"],
      claude_agents: ["claude_agents"],
      claude_config: ["claude_config"],
      claude_skill_overrides: ["claude_config"],
      claude_code_mode: ["claude_config"],
      cursor_setup: ["cursor_agents", "cursor_mcp"],
      copilot_rules: ["copilot_rules"],
      copilot_mcp: ["copilot_mcp"],
      pi_rules: ["pi_rules"],
      pi_mcp: ["pi_mcp"],
      kilo_rules: ["kilo_rules"],
      kilo_mcp: ["kilo_mcp"],
      antigravity_rules: ["antigravity_rules"],
      antigravity_mcp: ["antigravity_mcp"],
      grok_mcp: ["grok_mcp"],
    });
  });

  it("gates a surface by one target, claude_config by three, and never gates skills or the workspace bundle", () => {
    const gated = Object.values(TARGET_SURFACES).flat();
    expect(gated.filter((surface) => surface !== "claude_config").length).toBe(new Set(gated).size - 1);
    expect(gated.filter((surface) => surface === "claude_config")).toHaveLength(3);
    expect(targetIdForSurface("cursor_mcp")).toBe("cursor_setup");
    expect(targetIdForSurface("open_code_config")).toBe("opencode_config");
    for (const ungated of ["skills", "workspace_bundle"] as const) {
      expect(targetIdForSurface(ungated)).toBeNull();
    }
  });

  it("keeps each target's surfaces inside its own harness", () => {
    for (const [targetId, surfaces] of Object.entries(TARGET_SURFACES)) {
      const harnesses = new Set(surfaces.map(harnessForSurface));
      expect(harnesses.size, targetId).toBe(1);
      expect(targetId.startsWith(`${[...harnesses][0]}_`), targetId).toBe(true);
    }
    expect(harnessForSurface("workspace_bundle")).toBeNull();
  });

  it("defaults every target on except codex_config, claude_config, claude_skill_overrides, claude_code_mode, kilo_mcp, antigravity_mcp and grok_mcp", () => {
    const off = ["codex_config", "claude_config", "claude_skill_overrides", "claude_code_mode", "kilo_mcp", "antigravity_mcp", "grok_mcp"];
    for (const id of off) expect(DEFAULT_ENABLED_TARGET_IDS).not.toContain(id);
    const expected = (Object.keys(TARGET_SURFACES) as SetupTargetId[]).filter((id) => !off.includes(id));
    expect([...DEFAULT_ENABLED_TARGET_IDS].sort()).toEqual(expected.sort());
  });
});

describe("target-filtered surfaces", () => {
  it("leaves codex_config out of a default Codex install but keeps its other surfaces", () => {
    expect(enabledSurfacesForHarness("codex", defaults())).toEqual(["codex_agents", "codex_rules", "skills"]);
  });

  it("adds codex_config back, in harness order, once the user enables it", () => {
    const settings = defaults({ enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, "codex_config"] });
    expect(enabledSurfacesForHarness("codex", settings)).toEqual(HARNESS_SURFACES.codex);
  });

  it("leaves claude_config out of a default Claude install and adds it back, in harness order, once enabled", () => {
    expect(enabledSurfacesForHarness("claude", defaults())).toEqual(["claude_rules", "claude_agents", "skills"]);
    const on = defaults({ enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, "claude_config"] });
    expect(enabledSurfacesForHarness("claude", on)).toEqual(HARNESS_SURFACES.claude);
    expect(targetIdForSurface("claude_config")).toBe("claude_config");
    expect(harnessForSurface("claude_config")).toBe("claude");
  });

  it("turns claude_config on with any of its three targets, and names the first", () => {
    expect(targetIdsForSurface("claude_config")).toEqual(["claude_config", "claude_skill_overrides", "claude_code_mode"]);
    expect(targetIdForSurface("claude_config")).toBe("claude_config");
    expect(targetIdsForSurface("skills")).toEqual([]);
    expect(DEFAULT_ENABLED_TARGET_IDS).not.toContain("claude_skill_overrides");
    for (const on of [["claude_config"], ["claude_skill_overrides"], ["claude_code_mode"], ["claude_config", "claude_skill_overrides"]]) {
      const settings = defaults({ enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, ...on] });
      expect(isSurfaceEnabled(settings, "claude_config")).toBe(true);
      expect(enabledSurfacesForHarness("claude", settings)).toEqual(HARNESS_SURFACES.claude);
    }
    expect(isSurfaceEnabled(defaults(), "claude_config")).toBe(false);
  });

  it("requests claude_config while Claude is on even with both targets off, so the app can take its values out", () => {
    expect(enabledSurfacesForHarness("claude", defaults())).not.toContain("claude_config");
    expect(requestedSurfacesForHarness("claude", defaults())).toEqual(HARNESS_SURFACES.claude);
    expect(requestedSurfacesForHarness("codex", defaults())).not.toContain("codex_config");
    expect(requestedSurfacesForHarness("claude", defaults({ enabled_harness_ids: ["codex"] }))).toEqual([]);
    expect(requestedSetupSurfaces(defaults())).toContain("claude_config");
    expect(requestedSetupSurfaces(defaults({ enabled_harness_ids: ["codex"] }))).not.toContain("claude_config");
  });

  it("requests the MCP files with their targets off while the harness is on, so the Playwright entry can go", () => {
    const cursorOff = defaults({ enabled_target_ids: DEFAULT_ENABLED_TARGET_IDS.filter(id => id !== "cursor_setup") });
    expect(enabledSurfacesForHarness("cursor", cursorOff)).not.toContain("cursor_mcp");
    expect(requestedSurfacesForHarness("cursor", cursorOff)).toContain("cursor_mcp");
    // Cursor's agents stay where they are: only the entry is taken out.
    expect(requestedSurfacesForHarness("cursor", cursorOff)).not.toContain("cursor_agents");
    const lightOn = defaults({ enabled_harness_ids: ["kilo", "grok"] });
    expect(requestedSurfacesForHarness("kilo", lightOn)).toContain("kilo_mcp");
    expect(requestedSurfacesForHarness("grok", lightOn)).toContain("grok_mcp");
    expect(requestedSurfacesForHarness("kilo", defaults())).toEqual([]);
    for (const surface of ["cursor_mcp", "copilot_mcp", "pi_mcp", "kilo_mcp", "antigravity_mcp", "grok_mcp"] as const) {
      expect(RETIRING_SURFACES).toContain(surface);
    }
    expect(RETIRING_SURFACES).not.toContain("cursor_agents");
  });

  it("requests the OpenCode config with its target off while the harness is on, so the app's values can go", () => {
    const off = defaults({
      enabled_harness_ids: ["opencode"],
      enabled_target_ids: DEFAULT_ENABLED_TARGET_IDS.filter(id => id !== "opencode_config"),
    });
    expect(enabledSurfacesForHarness("opencode", off)).not.toContain("open_code_config");
    expect(requestedSurfacesForHarness("opencode", off)).toContain("open_code_config");
    expect(RETIRING_SURFACES).toContain("open_code_config");
    // Turning the harness off never removes anything.
    expect(requestedSurfacesForHarness("opencode", defaults({ enabled_harness_ids: [] }))).toEqual([]);
  });

  it("keeps claude_config in an update once the attribution target alone is off, so its values can go", () => {
    const overridesOnly = defaults({ enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, "claude_skill_overrides"] });
    expect(enabledSurfacesForHarness("claude", overridesOnly)).toContain("claude_config");
    expect(requestedSetupSurfaces(overridesOnly)).toContain("claude_config");
    expect(requestedSurfacesForHarness("claude", defaults())).toContain("claude_config");
  });

  it("keeps skills surfaces when every target of a harness is off", () => {
    const settings = defaults({ enabled_target_ids: [] });
    expect(enabledSurfacesForHarness("claude", settings)).toEqual(["skills"]);
    expect(enabledSurfacesForHarness("opencode", settings)).toEqual(["skills"]);
    expect(enabledSurfacesForHarness("cursor", settings)).toEqual(["skills"]);
  });

  it("treats the cursor_setup toggle as gating both cursor_agents and cursor_mcp", () => {
    const off = defaults({ enabled_target_ids: DEFAULT_ENABLED_TARGET_IDS.filter((id) => id !== "cursor_setup") });
    expect(enabledSurfacesForHarness("cursor", off)).toEqual(["skills"]);
  });

  it("returns nothing for a disabled harness, even for ungated skills", () => {
    const settings = defaults({ enabled_harness_ids: ["opencode", "claude", "cursor"] });
    expect(enabledSurfacesForHarness("codex", settings)).toEqual([]);
    expect(isSurfaceEnabled(settings, "codex_rules")).toBe(false);
    // The skills surface is global: it is on whichever harnesses are, but a disabled harness's page offers nothing.
    expect(isSurfaceEnabled(settings, "skills")).toBe(true);
    expect(harnessSurfaceStates("codex", settings).every((state) => !state.enabled)).toBe(true);
  });

  it("enables the workspace bundle independently of any harness or target", () => {
    expect(isSurfaceEnabled(defaults({ enabled_harness_ids: [], enabled_target_ids: [] }), "workspace_bundle")).toBe(true);
  });

  it("builds the all-surfaces request from workspace plus enabled harnesses", () => {
    const surfaces = enabledSetupSurfaces(defaults());
    expect(surfaces).toEqual(
      ALL_SURFACES.filter(
        (surface) => surface !== "codex_config" && surface !== "claude_config" && !LIGHT_SURFACES.includes(surface),
      ),
    );
    expect(surfaces[0]).toBe("workspace_bundle");

    const claudeOnly = defaults({ enabled_harness_ids: ["claude"] });
    expect(enabledSetupSurfaces(claudeOnly)).toEqual(["workspace_bundle", "claude_rules", "claude_agents", "skills"]);
    // Skills are requested once, however many harnesses list them, and not at all when none is enabled.
    expect(enabledSetupSurfaces(defaults()).filter((surface) => surface === "skills")).toHaveLength(1);
    expect(enabledSetupSurfaces(defaults({ enabled_harness_ids: [] }))).toEqual(["workspace_bundle"]);
  });

  it("reports per-surface state with the gating target for the UI", () => {
    expect(harnessSurfaceStates("codex", defaults())).toEqual([
      { surface: "codex_config", enabled: false, targetId: "codex_config" },
      { surface: "codex_agents", enabled: true, targetId: "codex_agents" },
      { surface: "codex_rules", enabled: true, targetId: "codex_rules" },
      { surface: "skills", enabled: true, targetId: null },
    ]);
  });

  it("never returns a surface the backend would skip", () => {
    // Backend rule: harness enabled AND (ungated OR target enabled).
    const settings = defaults({ enabled_target_ids: ["claude_rules"], enabled_harness_ids: ["claude", "cursor"] });
    expect(enabledSetupSurfaces(settings)).toEqual([
      "workspace_bundle",
      "claude_rules",
      "skills",
    ]);
  });
});

describe("the light tier (Copilot, Pi, Kilo, Antigravity, Grok)", () => {
  it("is off by default: the defaults are the four central harnesses, as the backend's HarnessId::DEFAULT_ON", () => {
    expect([...DEFAULT_ENABLED_HARNESS_IDS]).toEqual(["codex", "opencode", "claude", "cursor"]);
    expect([...DEFAULT_ENABLED_HARNESS_IDS]).toEqual([...CENTRAL_AGENTS]);
    expect([...INSTALL_AGENTS]).toEqual([...CENTRAL_AGENTS, ...LIGHT_AGENTS]);
    expect([...LIGHT_AGENTS]).toEqual(["copilot", "pi", "kilo", "antigravity", "grok"]);
  });

  it("sits in the tab order by support tier: the primary harnesses first, then the best-effort ones", () => {
    expect(HARNESS_NAV_ORDER).toEqual(["codex", "opencode", "antigravity", "claude", "cursor", "copilot", "pi", "kilo", "grok"]);
    expect(HARNESS_NAV_ORDER).toEqual([...PRIMARY_AGENTS, ...BEST_EFFORT_AGENTS]);
    expect([...HARNESS_NAV_ORDER].sort()).toEqual([...INSTALL_AGENTS].sort());
    expect(HARNESS_LABELS.copilot).toBe("Copilot");
    expect(HARNESS_LABELS.antigravity).toBe("Antigravity");
    expect(Object.keys(HARNESS_LABELS).sort()).toEqual([...INSTALL_AGENTS].sort());
  });

  it("has a support tier of its own, independent of central and light, that changes no default", () => {
    expect([...PRIMARY_AGENTS]).toEqual(["codex", "opencode", "antigravity", "claude"]);
    expect([...BEST_EFFORT_AGENTS]).toEqual(["cursor", "copilot", "pi", "kilo", "grok"]);
    expect([...PRIMARY_AGENTS, ...BEST_EFFORT_AGENTS].sort()).toEqual([...INSTALL_AGENTS].sort());
    for (const harness of PRIMARY_AGENTS) expect(supportTier(harness)).toBe("primary");
    for (const harness of BEST_EFFORT_AGENTS) expect(supportTier(harness)).toBe("best_effort");
    // Antigravity is primary but stays light and off by default; Cursor is best effort but stays central and on.
    expect(isLightAgent("antigravity")).toBe(true);
    expect(DEFAULT_ENABLED_HARNESS_IDS).not.toContain("antigravity");
    expect(isLightAgent("cursor")).toBe(false);
    expect(DEFAULT_ENABLED_HARNESS_IDS).toContain("cursor");
  });

  it("knows a light harness page and a light agent, and nothing else", () => {
    for (const harness of LIGHT_AGENTS) {
      expect(harnessForView(harness)).toBe(harness);
      expect(isLightAgent(harness)).toBe(true);
    }
    for (const harness of CENTRAL_AGENTS) expect(isLightAgent(harness)).toBe(false);
    for (const other of ["start", "library", "settings", "copilots", ""]) expect(harnessForView(other)).toBeNull();
  });

  it("offers Grok only the skills and its MCP entry: it reads Claude Code's rules file, and its MCP target starts off", () => {
    expect(HARNESS_SURFACES.grok).toEqual(["skills", "grok_mcp"]);
    expect(harnessForSurface("grok_mcp")).toBe("grok");
    expect(targetIdForSurface("grok_mcp")).toBe("grok_mcp");
    const on = defaults({ enabled_harness_ids: ["grok"] });
    expect(enabledSurfacesForHarness("grok", on)).toEqual(["skills"]);
    expect(harnessSurfaceStates("grok", on)).toEqual([
      { surface: "skills", enabled: true, targetId: null },
      { surface: "grok_mcp", enabled: false, targetId: "grok_mcp" },
    ]);
    const mcpOn = defaults({ enabled_harness_ids: ["grok"], enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, "grok_mcp"] });
    expect(enabledSetupSurfaces(mcpOn)).toEqual(["workspace_bundle", "skills", "grok_mcp"]);
  });

  it("offers its rules file and its MCP entry, each gated by the harness's own target, and the shared skills surface", () => {
    for (const harness of LIGHT_AGENTS.filter((harness) => harness !== "grok")) {
      const rules = `${harness}_rules` as SetupSurfaceId;
      const mcp = `${harness}_mcp` as SetupSurfaceId;
      expect(HARNESS_SURFACES[harness]).toEqual([rules, "skills", mcp]);
      expect(harnessForSurface(rules)).toBe(harness);
      expect(harnessForSurface(mcp)).toBe(harness);
      // Kilo's MCP target starts off (it edits Kilo's main config file), and so does Antigravity's.
      const mcpOn = harness !== "kilo" && harness !== "antigravity";
      const on = defaults({ enabled_harness_ids: [harness] });
      expect(enabledSurfacesForHarness(harness, on)).toEqual(mcpOn ? [rules, "skills", mcp] : [rules, "skills"]);
      expect(harnessSurfaceStates(harness, on)).toEqual([
        { surface: rules, enabled: true, targetId: rules },
        { surface: "skills", enabled: true, targetId: null },
        { surface: mcp, enabled: mcpOn, targetId: mcp },
      ]);
      expect(enabledSurfacesForHarness(harness, defaults())).toEqual([]);
      // The target toggles alone switch the files off; skills stay.
      const targetsOff = defaults({
        enabled_harness_ids: [harness],
        enabled_target_ids: DEFAULT_ENABLED_TARGET_IDS.filter((id) => id !== rules && id !== mcp),
      });
      expect(enabledSurfacesForHarness(harness, targetsOff)).toEqual(["skills"]);
      // Each target switches only its own surface.
      const rulesOff = defaults({
        enabled_harness_ids: [harness],
        enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, mcp].filter((id) => id !== rules),
      });
      expect(enabledSurfacesForHarness(harness, rulesOff)).toEqual(["skills", mcp]);
    }
  });

  it("defaults the light targets on, the MCP targets of Kilo, Antigravity and Grok aside, and puts them after cursor_setup, as the backend registry does", () => {
    for (const harness of LIGHT_AGENTS.filter((harness) => harness !== "grok")) expect(DEFAULT_ENABLED_TARGET_IDS).toContain(`${harness}_rules`);
    for (const harness of ["copilot", "pi"] as const) expect(DEFAULT_ENABLED_TARGET_IDS).toContain(`${harness}_mcp`);
    expect(DEFAULT_ENABLED_TARGET_IDS.slice(-6)).toEqual([
      "copilot_rules",
      "copilot_mcp",
      "pi_rules",
      "pi_mcp",
      "kilo_rules",
      "antigravity_rules",
    ]);
  });

  it("adds only the surfaces of the enabled light harnesses to an update-all request", () => {
    const withLight = defaults({ enabled_harness_ids: [...INSTALL_AGENTS] });
    expect(enabledSetupSurfaces(withLight)).toEqual([
      ...enabledSetupSurfaces(defaults()),
      "copilot_rules",
      "copilot_mcp",
      "pi_rules",
      "pi_mcp",
      "kilo_rules",
      "antigravity_rules",
    ]);
    expect(enabledSetupSurfaces(defaults({ enabled_harness_ids: ["pi"] }))).toEqual(["workspace_bundle", "pi_rules", "skills", "pi_mcp"]);
    // Kilo's entry joins the request once its target is switched on.
    const kiloMcp = defaults({ enabled_harness_ids: ["kilo"], enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, "kilo_mcp"] });
    expect(enabledSetupSurfaces(kiloMcp)).toEqual(["workspace_bundle", "kilo_rules", "skills", "kilo_mcp"]);
    // So does Antigravity's.
    expect(enabledSetupSurfaces(defaults({ enabled_harness_ids: ["antigravity"] }))).toEqual([
      "workspace_bundle",
      "antigravity_rules",
      "skills",
    ]);
    const antigravityMcp = defaults({
      enabled_harness_ids: ["antigravity"],
      enabled_target_ids: [...DEFAULT_ENABLED_TARGET_IDS, "antigravity_mcp"],
    });
    expect(enabledSetupSurfaces(antigravityMcp)).toEqual(["workspace_bundle", "antigravity_rules", "skills", "antigravity_mcp"]);
  });
});
