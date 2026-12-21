import { act, renderHook, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SETTINGS_CONFLICT_ERROR } from "../lib/appSettingsMutation";
import { useAppSettingsController } from "./useAppSettingsController";
import { useEffectiveSkillLoads } from "./useEffectiveSkillLoads";
import { useWorkspaceHealthController } from "./useWorkspaceHealthController";
import type { AppSettings } from "../types";

const invoke = vi.fn();
const { confirmMock } = vi.hoisted(() => ({ confirmMock: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

vi.mock("../components/ConfirmDialog", () => ({
  useConfirm: () => confirmMock,
}));

const baseSettings: AppSettings = {
  appearance: "dark",
  app_font_size: "medium",
  workspace_path: null,
  enabled_target_ids: ["codex_rules"],
  enabled_harness_ids: ["codex", "opencode", "claude", "cursor"],
  accent_color: null,
  background_color: null,
  foreground_color: null,
  motion: "full",
  landing_view: "start",
  revision: 1,
};

function createDeps() {
  return {
    setError: vi.fn(),
    appliedWorkspacePathRef: { current: undefined as string | null | undefined },
    workspaceLoadGenerationRef: { current: 0 },
    isWorkspaceLoadCurrent: () => true,
    beginWorkspaceLoadGeneration: vi.fn(() => 0),
    resetWorkspaceBoundState: vi.fn(),
    loadWorkspaceDiagnostics: vi.fn(async () => {}),
    loadWorkspaceResources: vi.fn(async () => {}),
  };
}

function mockInitialLoad(settings = baseSettings) {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "get_settings") return Promise.resolve({ settings, load_warning: null });
    if (cmd === "get_agent_targets") return Promise.resolve([]);
    return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
  });
}

describe("useAppSettingsController loadSettings", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("keeps load_warning visible in settings status", async () => {
    const warning = "settings file was corrupt and moved to a local backup; using defaults";
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_settings") {
        return Promise.resolve({ settings: baseSettings, load_warning: warning });
      }
      if (cmd === "get_agent_targets") return Promise.resolve([]);
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    const { result } = renderHook(() => useAppSettingsController(createDeps()));

    await act(async () => {
      await result.current.loadSettings();
    });

    expect(result.current.settingsMsg).toEqual({ ok: false, text: warning });
  });

  it("resets workspace resources once when a reload drops a stale custom path", async () => {
    const deps = createDeps();
    deps.beginWorkspaceLoadGeneration.mockReturnValue(7);
    mockInitialLoad({ ...baseSettings, workspace_path: "/custom" });
    const { result } = renderHook(() => useAppSettingsController(deps));
    await act(async () => { await result.current.loadSettings(); });
    expect(deps.beginWorkspaceLoadGeneration).not.toHaveBeenCalled();

    mockInitialLoad();
    await act(async () => { await result.current.loadSettings(); });
    await act(async () => { await result.current.loadSettings(); });
    expect(deps.appliedWorkspacePathRef.current).toBeNull();
    expect(deps.beginWorkspaceLoadGeneration).toHaveBeenCalledExactlyOnceWith(deps.resetWorkspaceBoundState);
    expect(deps.loadWorkspaceDiagnostics).toHaveBeenCalledExactlyOnceWith(7);
    expect(deps.loadWorkspaceResources).toHaveBeenCalledExactlyOnceWith(7);
  });

  it("clears settings status when load has no warning", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));

    await act(async () => {
      await result.current.loadSettings();
    });

    expect(result.current.settingsMsg).toBeNull();
  });
});

describe("useAppSettingsController stale loads", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("ignores a delayed load that finishes after the user changed settings", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    let resolveGet: (value: unknown) => void = () => {};
    const delayed = new Promise(resolve => {
      resolveGet = resolve;
    });
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_settings") return delayed;
      if (cmd === "get_agent_targets") return Promise.resolve([]);
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });
    let loading: Promise<void>;
    await act(async () => {
      loading = result.current.loadSettings();
    });
    await act(async () => {
      result.current.setAppFontSize("extra-large");
    });
    await act(async () => {
      resolveGet({ settings: baseSettings, load_warning: null });
      await loading!;
    });

    expect(result.current.appSettings?.app_font_size).toBe("extra-large");
    expect(result.current.settingsDirty).toBe(true);
  });

  it("lets the newest of two overlapping loads win", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    const resolvers: Array<(value: unknown) => void> = [];
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_settings") return new Promise(resolve => resolvers.push(resolve));
      if (cmd === "get_agent_targets") return Promise.resolve([]);
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });
    let first: Promise<void>;
    let second: Promise<void>;
    await act(async () => {
      first = result.current.loadSettings();
      second = result.current.loadSettings();
    });
    await act(async () => {
      resolvers[1]({ settings: { ...baseSettings, app_font_size: "large", revision: 3 }, load_warning: null });
      await second!;
      resolvers[0]({ settings: { ...baseSettings, app_font_size: "small", revision: 2 }, load_warning: null });
      await first!;
    });

    expect(result.current.appSettings?.app_font_size).toBe("large");
  });
});

describe("useAppSettingsController setAppFontSize", () => {
  beforeEach(() => {
    invoke.mockReset();
    mockInitialLoad();
  });

  it("persists extra-large through setAppFontSize", async () => {
    mockInitialLoad();
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings }) => {
      if (cmd === "update_settings") {
        return Promise.resolve({ ...(args?.settings ?? baseSettings), revision: 2 });
      }
      if (cmd === "get_settings") {
        return Promise.resolve({ settings: baseSettings, load_warning: null });
      }
      if (cmd === "get_agent_targets") return Promise.resolve([]);
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    await act(async () => {
      result.current.setAppFontSize("extra-large");
    });

    await waitFor(() => expect(result.current.appSettings?.app_font_size).toBe("extra-large"));
  });
});

describe("useAppSettingsController autosave", () => {
  beforeEach(() => {
    invoke.mockReset();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  async function advance(ms: number) {
    await act(async () => {
      await vi.advanceTimersByTimeAsync(ms);
    });
  }

  it("persists a font size change through autosave", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings }) => {
      if (cmd === "update_settings") return Promise.resolve({ ...args?.settings, revision: 2 });
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      result.current.setAppFontSize("extra-large");
    });
    await advance(700);

    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(1);
    expect(updates[0][1].settings.app_font_size).toBe("extra-large");
    expect(updates[0][1].expectedRevision).toBe(1);
    expect(result.current.settingsSaveStatus).toBe("saved");
  });

  it("flushSettings writes an edit that is still inside the autosave delay, and has nothing to do when clean", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings }) => {
      if (cmd === "update_settings") return Promise.resolve({ ...args?.settings, revision: 2 });
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });
    let flushed: boolean | null = null;
    await act(async () => {
      flushed = await result.current.flushSettings();
    });
    expect(flushed).toBe(true);
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "update_settings")).toHaveLength(0);

    await act(async () => {
      result.current.setAppFontSize("large");
    });
    // 100 ms in: the 600 ms delay has not fired.
    await advance(100);
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "update_settings")).toHaveLength(0);
    await act(async () => {
      flushed = await result.current.flushSettings();
    });
    expect(flushed).toBe(true);
    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(1);
    expect(updates[0][1].settings.app_font_size).toBe("large");
    expect(result.current.settingsSaveStatus).toBe("saved");
  });

  it("keeps the saved skill selection readable if disabling OpenCode fails to autosave", async () => {
    const deps = createDeps();
    mockInitialLoad({ ...baseSettings, enabled_harness_ids: ["opencode"] });
    const { result } = renderHook(() => {
      const settings = useAppSettingsController(deps);
      const health = useWorkspaceHealthController(deps);
      const skills = useEffectiveSkillLoads({
        dataFolderOk: true,
        busy: false,
        enabledHarnessIds: settings.savedSelection?.harnessIds ?? [],
        opencodeReady: health.opencodeRuntimeHealthSettled,
        opencodeMajor: health.opencodeRuntimeHealth?.cli?.major,
      });
      return { settings, health, skills };
    });
    await act(async () => { await result.current.settings.loadSettings(); });
    const loads = { harnesses: [], foreign_duplicates: [] };
    let finish!: () => void;
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === "get_opencode_runtime_health") return new Promise(resolve => {
        finish = () => resolve({ cli: { major: 2 } });
      });
      if (cmd === "get_effective_skill_loads") return loads;
      if (cmd === "update_settings") throw new Error("write failed");
      throw new Error(`unexpected invoke: ${cmd}`);
    });
    await act(async () => { void result.current.health.loadOpenCodeRuntimeHealth(); });
    await act(async () => {
      result.current.settings.toggleHarness("opencode");
      result.current.health.clearHarnessHealth("opencode");
    });
    await advance(1000);
    expect(result.current.settings.settingsSaveStatus).toBe("error");
    expect(result.current.settings.savedSelection?.harnessIds).toEqual(["opencode"]);
    await act(async () => finish());
    expect(result.current.health.opencodeRuntimeHealth).toBeNull();
    expect(result.current.skills.loads).toEqual(loads);
    await act(async () => result.current.skills.refresh());
    expect(result.current.skills.loading).toBe(false);
  });

  it("flushSettings says no when the write fails", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });
    invoke.mockImplementation((cmd: string) => Promise.reject(new Error(`${cmd} failed`)));
    await act(async () => {
      result.current.setAppFontSize("large");
    });
    let flushed: boolean | null = null;
    await act(async () => {
      flushed = await result.current.flushSettings();
    });
    expect(flushed).toBe(false);
  });

  it("advances the revision when the user keeps editing during an in-flight save", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    let resolveFirst: (value: AppSettings) => void = () => {};
    let sentFirst: AppSettings | undefined;
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings; expectedRevision?: number }) => {
      if (cmd === "update_settings") {
        if (args?.expectedRevision === 1) {
          sentFirst = args.settings;
          return new Promise<AppSettings>(resolve => {
            resolveFirst = resolve;
          });
        }
        return Promise.resolve({ ...args?.settings, revision: (args?.expectedRevision ?? 0) + 1 });
      }
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      result.current.setAppFontSize("large");
    });
    await advance(700);
    expect(sentFirst?.app_font_size).toBe("large");

    // Edit while the first save is still in flight.
    await act(async () => {
      result.current.setAppearance("light");
    });
    await act(async () => {
      resolveFirst({ ...sentFirst!, revision: 2 });
    });
    await advance(700);

    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(2);
    expect(updates[1][1].expectedRevision).toBe(2);
    expect(updates[1][1].settings.appearance).toBe("light");
    expect(updates[1][1].settings.app_font_size).toBe("large");
    expect(result.current.settingsSaveStatus).toBe("saved");
    expect(result.current.appSettings?.revision).toBe(3);
    expect(result.current.appSettings?.appearance).toBe("light");
  });

  it("rebases pending edits onto the latest settings after a conflict and retries once", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    const server: AppSettings = { ...baseSettings, revision: 7 };
    let updateCalls = 0;
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings; expectedRevision?: number }) => {
      if (cmd === "update_settings") {
        updateCalls += 1;
        if (updateCalls === 1) return Promise.reject(new Error(SETTINGS_CONFLICT_ERROR));
        return Promise.resolve({ ...args?.settings, revision: 8 });
      }
      if (cmd === "get_settings") return Promise.resolve({ settings: server, load_warning: null });
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      result.current.setMotion("off");
    });
    await act(async () => {
      await result.current.retrySaveSettings();
    });

    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(2);
    expect(updates[1][1].expectedRevision).toBe(7);
    expect(updates[1][1].settings.motion).toBe("off");
    expect(result.current.settingsSaveStatus).toBe("saved");
    expect(result.current.appSettings?.motion).toBe("off");
    expect(result.current.appSettings?.revision).toBe(8);
  });

  it("keeps a pending landing_view edit when a conflict is rebased", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    let updateCalls = 0;
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings }) => {
      if (cmd === "update_settings") {
        updateCalls += 1;
        if (updateCalls === 1) return Promise.reject(new Error(SETTINGS_CONFLICT_ERROR));
        return Promise.resolve({ ...args?.settings, revision: 4 });
      }
      if (cmd === "get_settings") return Promise.resolve({ settings: { ...baseSettings, revision: 3 }, load_warning: null });
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      result.current.setLandingView("library");
    });
    await act(async () => {
      await result.current.retrySaveSettings();
    });

    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates[1][1].settings.landing_view).toBe("library");
    expect(result.current.appSettings?.landing_view).toBe("library");
  });

  it("reports an error and keeps edits when the retry conflicts again", async () => {
    mockInitialLoad();
    const { result } = renderHook(() => useAppSettingsController(createDeps()));
    await act(async () => {
      await result.current.loadSettings();
    });

    invoke.mockImplementation((cmd: string) => {
      if (cmd === "update_settings") return Promise.reject(new Error(SETTINGS_CONFLICT_ERROR));
      if (cmd === "get_settings") return Promise.resolve({ settings: { ...baseSettings, revision: 3 }, load_warning: null });
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      result.current.setAppearance("light");
    });
    await act(async () => {
      await result.current.retrySaveSettings();
    });

    expect(invoke.mock.calls.filter(([cmd]) => cmd === "update_settings")).toHaveLength(2);
    expect(result.current.settingsSaveStatus).toBe("error");
    expect(result.current.appSettings?.appearance).toBe("light");
  });
});

describe("useAppSettingsController resetSettings", () => {
  const customised: AppSettings = {
    ...baseSettings,
    revision: 4,
    appearance: "light",
    app_font_size: "large",
    accent_color: "#ff0000",
    motion: "subtle",
    landing_view: "library",
    workspace_path: "/tmp/workspace",
  };

  beforeEach(() => {
    invoke.mockReset();
    confirmMock.mockReset();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  async function loadCustomised() {
    mockInitialLoad(customised);
    const deps = createDeps();
    const hook = renderHook(() => useAppSettingsController(deps));
    await act(async () => {
      await hook.result.current.loadSettings();
    });
    return hook;
  }

  it("does nothing when the confirmation is declined", async () => {
    confirmMock.mockResolvedValue(false);
    const { result } = await loadCustomised();
    invoke.mockClear();

    await act(async () => {
      await result.current.resetSettings();
    });

    expect(confirmMock).toHaveBeenCalledTimes(1);
    expect(invoke).not.toHaveBeenCalled();
    expect(result.current.appSettings?.appearance).toBe("light");
  });

  it("resets appearance only, keeps workspace fields, and applies the saved response", async () => {
    confirmMock.mockResolvedValue(true);
    const { result } = await loadCustomised();
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings }) => {
      if (cmd === "update_settings") return Promise.resolve({ ...args?.settings, revision: 5 });
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      await result.current.resetSettings();
    });

    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(1);
    const sent = updates[0][1].settings as AppSettings;
    expect(updates[0][1].expectedRevision).toBe(4);
    expect(sent.appearance).toBe("dark");
    expect(sent.app_font_size).toBe("medium");
    expect(sent.accent_color).toBeNull();
    expect(sent.motion).toBe("full");
    expect(sent.workspace_path).toBe("/tmp/workspace");
    expect(sent.landing_view).toBe("library");

    expect(result.current.appSettings?.revision).toBe(5);
    expect(result.current.appSettings?.appearance).toBe("dark");
    expect(result.current.colorResetKey).toBe(1);
    expect(result.current.settingsMsg).toEqual({ ok: true, text: "appearance reset to defaults" });
    expect(result.current.settingsSaveStatus).toBe("saved");
  });

  it("autosaves the next edit after a reset against the new revision", async () => {
    confirmMock.mockResolvedValue(true);
    const { result } = await loadCustomised();
    invoke.mockImplementation((cmd: string, args?: { settings?: AppSettings; expectedRevision?: number }) => {
      if (cmd === "update_settings") {
        return Promise.resolve({ ...args?.settings, revision: (args?.expectedRevision ?? 0) + 1 });
      }
      return Promise.reject(new Error(`unexpected invoke: ${cmd}`));
    });

    await act(async () => {
      await result.current.resetSettings();
    });
    await act(async () => {
      result.current.setAppFontSize("small");
    });
    await act(async () => {
      await vi.advanceTimersByTimeAsync(700);
    });

    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(2);
    expect(updates[1][1].expectedRevision).toBe(5);
    expect(updates[1][1].settings.app_font_size).toBe("small");
    expect(result.current.settingsSaveStatus).toBe("saved");
  });
});

describe("useAppSettingsController resetActiveWorkspace", () => {
  const custom = { ...baseSettings, workspace_path: "/tmp/other", revision: 3 };

  beforeEach(() => {
    invoke.mockReset();
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  async function loaded(deps = createDeps()) {
    mockInitialLoad(custom);
    const hook = renderHook(() => useAppSettingsController(deps));
    await act(async () => {
      await hook.result.current.loadSettings();
    });
    return { ...hook, deps };
  }

  it("drops the saved folder through its own command, then reloads what is bound to the workspace", async () => {
    const { result, deps } = await loaded();
    const order: string[] = [];
    invoke.mockImplementation(async (cmd: string) => {
      order.push(cmd);
      if (cmd === "reset_active_workspace_path") return { ...custom, workspace_path: null, revision: 4 };
      throw new Error(`unexpected invoke: ${cmd}`);
    });
    deps.beginWorkspaceLoadGeneration.mockImplementation(() => {
      order.push("begin generation");
      return 7;
    });

    let outcome: unknown;
    await act(async () => {
      outcome = await result.current.resetActiveWorkspace();
    });

    expect(outcome).toEqual({ ok: true });
    expect(invoke).toHaveBeenCalledWith("reset_active_workspace_path");
    // Workspace-bound state is only reset once the backend accepted the reset.
    expect(order).toEqual(["reset_active_workspace_path", "begin generation"]);
    expect(deps.beginWorkspaceLoadGeneration).toHaveBeenCalledWith(deps.resetWorkspaceBoundState);
    expect(deps.loadWorkspaceDiagnostics).toHaveBeenCalledWith(7);
    expect(deps.loadWorkspaceResources).toHaveBeenCalledWith(7);
    expect(result.current.appSettings?.workspace_path).toBeNull();
    expect(result.current.appSettings?.revision).toBe(4);
    expect(deps.appliedWorkspacePathRef.current).toBeNull();
    expect(result.current.settingsSaveStatus).toBe("saved");
  });

  it("returns the backend's reason for a refusal and leaves the current workspace untouched", async () => {
    const { result, deps } = await loaded();
    invoke.mockRejectedValue("RIGGVERK_WORKSPACE_PATH is set and overrides the saved workspace; unset it to reset the workspace");

    let outcome: unknown;
    await act(async () => {
      outcome = await result.current.resetActiveWorkspace();
    });

    expect(outcome).toEqual({
      ok: false,
      message: "RIGGVERK_WORKSPACE_PATH is set and overrides the saved workspace; unset it to reset the workspace",
    });
    expect(deps.beginWorkspaceLoadGeneration).not.toHaveBeenCalled();
    expect(deps.resetWorkspaceBoundState).not.toHaveBeenCalled();
    expect(deps.loadWorkspaceResources).not.toHaveBeenCalled();
    expect(deps.setError).not.toHaveBeenCalled();
    expect(result.current.appSettings?.workspace_path).toBe("/tmp/other");
  });

  it("keeps an edit that is still waiting for its autosave on top of the reset settings", async () => {
    const { result } = await loaded();
    await act(async () => {
      result.current.setAppFontSize("large");
    });
    invoke.mockImplementation(async (cmd: string, args?: { settings?: AppSettings; expectedRevision?: number }) => {
      if (cmd === "reset_active_workspace_path") return { ...custom, workspace_path: null, revision: 4 };
      if (cmd === "update_settings") return { ...args?.settings, revision: (args?.expectedRevision ?? 0) + 1 };
      throw new Error(`unexpected invoke: ${cmd}`);
    });

    await act(async () => {
      await result.current.resetActiveWorkspace();
    });

    // The cleared workspace path and the pending font size both survive; the autosave then writes both once.
    expect(result.current.appSettings?.workspace_path).toBeNull();
    expect(result.current.appSettings?.app_font_size).toBe("large");
    await act(async () => {
      await vi.advanceTimersByTimeAsync(700);
    });
    const updates = invoke.mock.calls.filter(([cmd]) => cmd === "update_settings");
    expect(updates).toHaveLength(1);
    expect(updates[0][1].expectedRevision).toBe(4);
    expect(updates[0][1].settings.workspace_path).toBeNull();
    expect(updates[0][1].settings.app_font_size).toBe("large");
  });

  it("refuses a second reset while one is running", async () => {
    const { result } = await loaded();
    let finish: (settings: AppSettings) => void = () => {};
    invoke.mockImplementation(() => new Promise<AppSettings>(resolveReset => {
      finish = resolveReset;
    }));

    let first: Promise<unknown> = Promise.resolve();
    await act(async () => {
      first = result.current.resetActiveWorkspace();
      await Promise.resolve();
    });
    let second: unknown;
    await act(async () => {
      second = await result.current.resetActiveWorkspace();
    });
    expect(second).toEqual({ ok: false, message: "a workspace change is already running" });

    await act(async () => {
      finish({ ...custom, workspace_path: null, revision: 4 });
      await first;
    });
    expect(invoke.mock.calls.filter(([cmd]) => cmd === "reset_active_workspace_path")).toHaveLength(1);
  });

  it("refuses while a workspace task runs, before the backend is asked", async () => {
    mockInitialLoad(custom);
    const deps = createDeps();
    const { result, rerender } = renderHook(
      (props: { label: string | null }) => useAppSettingsController({ ...deps, workspaceTaskLabel: props.label }),
      { initialProps: { label: null as string | null } },
    );
    await act(async () => {
      await result.current.loadSettings();
    });
    invoke.mockClear();
    rerender({ label: "apply" });

    let outcome: unknown;
    await act(async () => {
      outcome = await result.current.resetActiveWorkspace();
    });

    expect(outcome).toEqual({ ok: false, message: "apply is running; wait for it to finish before switching workspace" });
    expect(invoke).not.toHaveBeenCalled();
    expect(deps.beginWorkspaceLoadGeneration).not.toHaveBeenCalled();
  });

  it("refuses before settings are loaded", async () => {
    const deps = createDeps();
    const { result } = renderHook(() => useAppSettingsController(deps));
    let outcome: unknown;
    await act(async () => {
      outcome = await result.current.resetActiveWorkspace();
    });
    expect(outcome).toEqual({ ok: false, message: "settings are not loaded yet" });
    expect(invoke).not.toHaveBeenCalled();
  });
});
