import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { version as APP_VERSION } from "../package.json";
import App from "./App";
import { defaultSettings } from "./lib/settingsDraft";
import type { AppSettings } from "./types";

const invokeMock = vi.fn();

// The bundled notes are generated from release-notes/*.md; these tests bring their own.
vi.mock("./generated/release-notes.json", () => ({
  default: { releases: [{ version: "0.1.0", sections: [{ title: "New", items: ["Show what changed after an update"] }] }] },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
  isTauri: () => true,
}));

interface Backend {
  settings: AppSettings;
  commandLog: string[];
  openResult: { success: boolean; stderr: string };
}

const DEFAULT_WORKSPACE = "/tmp/ws";

function installBackend(overrides: Partial<AppSettings> = {}): Backend {
  const backend: Backend = {
    settings: { ...defaultSettings(), revision: 1, ...overrides },
    commandLog: [],
    openResult: { success: true, stderr: "" },
  };
  invokeMock.mockImplementation((command: string, args?: { settings?: AppSettings; path?: string }) => {
    backend.commandLog.push(command);
    switch (command) {
      case "get_settings":
        return Promise.resolve({ settings: backend.settings, load_warning: null });
      case "update_settings":
        backend.settings = { ...(args?.settings ?? backend.settings), revision: (backend.settings.revision ?? 0) + 1 };
        return Promise.resolve(backend.settings);
      case "reset_active_workspace_path":
        backend.settings = { ...backend.settings, workspace_path: null, revision: (backend.settings.revision ?? 0) + 1 };
        return Promise.resolve(backend.settings);
      case "get_agent_targets":
      case "list_backups":
      case "list_docs":
      case "list_skills":
        return Promise.resolve([]);
      case "get_workspace_diagnostics":
        return Promise.resolve({
          candidate_path: backend.settings.workspace_path ?? DEFAULT_WORKSPACE,
          resolved_path: backend.settings.workspace_path ?? DEFAULT_WORKSPACE,
          valid: true,
          error: null,
          enabled_rule_targets: 0,
          total_rule_targets: 0,
          enabled_config_targets: 0,
          total_config_targets: 0,
          backup_root: "/tmp/backups",
          backup_root_exists: false,
        });
      case "list_agent_metadata":
        return Promise.resolve({ agents: [], warnings: [] });
      case "open_default_workspace_folder":
        return Promise.resolve({ success: backend.openResult.success, action: command, stdout: "", stderr: backend.openResult.stderr, exit_code: 1 });
      default:
        // Everything workspace-bound reports "no workspace selected", which the UI treats as an empty state.
        return Promise.reject(new Error("no workspace selected"));
    }
  });
  return backend;
}

function commandCount(backend: Backend, command: string): number {
  return backend.commandLog.filter(entry => entry === command).length;
}

describe("App", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  afterEach(() => {
    cleanup();
  });

  it("loads the backups list on mount so the Start chip is current", async () => {
    const backend = installBackend();
    render(<App />);
    await waitFor(() => expect(commandCount(backend, "list_backups")).toBeGreaterThanOrEqual(1));
  });

  it("opens the configured landing view through the normal navigation path and loads its data", async () => {
    const backend = installBackend({ landing_view: "library" });
    render(<App />);

    await waitFor(() => expect(commandCount(backend, "list_docs")).toBeGreaterThanOrEqual(1));
    await screen.findByRole("tablist", { name: "Library topics" });
  });

  it("does not navigate away from Settings when the landing page option changes", async () => {
    const backend = installBackend();
    render(<App />);
    await waitFor(() => expect(commandCount(backend, "get_settings")).toBeGreaterThanOrEqual(1));

    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    const settings = await screen.findByRole("region", { name: "Settings" });
    fireEvent.click(await screen.findByRole("radio", { name: "Library" }));

    await waitFor(() => expect(screen.getByRole("radio", { name: "Library" }).getAttribute("aria-checked")).toBe("true"));
    expect(screen.getByRole("region", { name: "Settings" })).toBe(settings);
    expect(commandCount(backend, "list_docs")).toBe(0);
  });

  it("shows an error banner when the OS opener reports a soft failure", async () => {
    const backend = installBackend();
    backend.openResult = { success: false, stderr: "no application knows how to open this" };
    render(<App />);
    await waitFor(() => expect(commandCount(backend, "get_settings")).toBeGreaterThanOrEqual(1));

    // The Overview page offers the default workspace folder action once diagnostics report a valid workspace.
    await screen.findByRole("region", { name: "Overview" });
    const folder = screen.getByRole("region", { name: "Workspace folder" });
    fireEvent.click(within(folder).getByRole("button", { name: /Workspace folder/ }));
    await act(async () => {
      fireEvent.click(within(folder).getByRole("button", { name: /Open folder/i }));
    });

    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain("no application knows how to open this"));
  });

  describe("a saved change of the agent selection", () => {
    async function openSettingsPage(backend: Backend) {
      render(<App />);
      await waitFor(() => expect(commandCount(backend, "get_settings")).toBeGreaterThanOrEqual(1));
      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      return screen.findByRole("region", { name: "Settings" });
    }

    it("reads the runtime health again once the toggle is saved, not only when it is made", async () => {
      const backend = installBackend();
      const settings = await openSettingsPage(backend);
      fireEvent.click(await within(settings).findByRole("switch", { name: "Copilot" }));
      await waitFor(() => expect(commandCount(backend, "update_settings")).toBe(1));
      const lastWrite = backend.commandLog.lastIndexOf("update_settings");
      await waitFor(() => expect(backend.commandLog.lastIndexOf("get_light_runtime_health")).toBeGreaterThan(lastWrite));
    });

    it("holds Update all while the change is still waiting to be saved", async () => {
      const backend = installBackend();
      const settings = await openSettingsPage(backend);
      fireEvent.click(await within(settings).findByRole("switch", { name: "Copilot" }));
      // Inside the autosave debounce: nothing is written yet.
      expect(commandCount(backend, "update_settings")).toBe(0);
      const updateAll = screen.getByRole("button", { name: "Update all" });
      expect(updateAll.getAttribute("aria-disabled")).toBe("true");
      expect(updateAll.getAttribute("title")).toBe("Saving target changes…");
      await waitFor(() => expect(commandCount(backend, "update_settings")).toBe(1));
    });
  });

  describe("workspace folder in Settings", () => {
    const originalShowModal = HTMLDialogElement.prototype.showModal;
    const originalClose = HTMLDialogElement.prototype.close;

    async function openSettings(backend: Backend) {
      render(<App />);
      await waitFor(() => expect(commandCount(backend, "get_settings")).toBeGreaterThanOrEqual(1));
      fireEvent.click(screen.getByRole("button", { name: "Settings" }));
      const settings = await screen.findByRole("region", { name: "Settings" });
      const workspace = await within(settings).findByRole("region", { name: "Workspace" });
      return within(within(workspace).getByRole("group", { name: "Data folder" }));
    }

    beforeEach(() => {
      // jsdom has no native modal dialog; emulate open/close and the `close` event browsers fire.
      HTMLDialogElement.prototype.showModal = vi.fn(function showModal(this: HTMLDialogElement) {
        this.setAttribute("open", "");
      });
      HTMLDialogElement.prototype.close = vi.fn(function close(this: HTMLDialogElement) {
        this.removeAttribute("open");
        this.dispatchEvent(new Event("close"));
      });
    });

    afterEach(() => {
      HTMLDialogElement.prototype.showModal = originalShowModal;
      HTMLDialogElement.prototype.close = originalClose;
    });

    it("offers no folder chooser, and c does nothing", async () => {
      const backend = installBackend({ workspace_path: "/tmp/other" });
      const row = await openSettings(backend);
      await waitFor(() => expect(row.getByText("/tmp/other")).toBeTruthy());
      expect(row.queryByRole("button", { name: /choose/ })).toBeNull();
      const commandsBefore = backend.commandLog.length;

      fireEvent.keyDown(screen.getByRole("radio", { name: "Overview" }), { key: "c" });

      expect(screen.queryByRole("dialog", { name: "Reset workspace folder" })).toBeNull();
      expect(backend.commandLog.length).toBe(commandsBefore);
      expect(backend.settings.workspace_path).toBe("/tmp/other");
    });

    it("asks before it resets a saved custom folder, and resets only once confirmed", async () => {
      const backend = installBackend({ workspace_path: "/tmp/other" });
      const row = await openSettings(backend);
      await waitFor(() => expect(row.getByText("/tmp/other")).toBeTruthy());
      const diagnosticsBefore = commandCount(backend, "get_workspace_diagnostics");

      fireEvent.click(row.getByRole("button", { name: /reset to default/ }));

      const dialog = await screen.findByRole("dialog", { name: "Reset workspace folder" });
      expect(dialog.textContent).toContain("Ownership records");
      expect(dialog.textContent).toContain("stay in /tmp/other");
      expect(commandCount(backend, "reset_active_workspace_path")).toBe(0);
      expect(backend.settings.workspace_path).toBe("/tmp/other");

      await act(async () => {
        fireEvent.click(within(dialog).getByRole("button", { name: "reset" }));
      });

      await waitFor(() => expect(row.getByText("/tmp/ws")).toBeTruthy());
      expect(commandCount(backend, "reset_active_workspace_path")).toBe(1);
      expect(backend.settings.workspace_path).toBeNull();
      expect(row.getByRole("status", { name: "Workspace change" }).textContent).toContain("workspace reset to the default");
      expect(commandCount(backend, "get_workspace_diagnostics")).toBeGreaterThan(diagnosticsBefore);
      expect(screen.getByRole("region", { name: "Settings" })).toBeTruthy();
    });

    it("keeps the custom folder when the confirmation is cancelled", async () => {
      const backend = installBackend({ workspace_path: "/tmp/other" });
      const row = await openSettings(backend);
      await waitFor(() => expect(row.getByText("/tmp/other")).toBeTruthy());

      fireEvent.click(row.getByRole("button", { name: /reset to default/ }));
      const dialog = await screen.findByRole("dialog", { name: "Reset workspace folder" });
      await act(async () => {
        fireEvent.keyDown(dialog, { key: "n" });
      });

      await waitFor(() => expect(screen.queryByRole("dialog", { name: "Reset workspace folder" })).toBeNull());
      expect(commandCount(backend, "reset_active_workspace_path")).toBe(0);
      expect(backend.settings.workspace_path).toBe("/tmp/other");
      expect(row.getByText("/tmp/other")).toBeTruthy();
      expect(row.getByRole("status", { name: "Workspace change" }).textContent).toBe("");
    });

    it("asks for the shifted R key too", async () => {
      const backend = installBackend({ workspace_path: "/tmp/other" });
      const row = await openSettings(backend);
      await waitFor(() => expect(row.getByText("/tmp/other")).toBeTruthy());

      fireEvent.keyDown(screen.getByRole("radio", { name: "Overview" }), { key: "R", shiftKey: true });

      await screen.findByRole("dialog", { name: "Reset workspace folder" });
      expect(commandCount(backend, "reset_active_workspace_path")).toBe(0);
    });

    it("has nothing to reset on the default folder", async () => {
      const backend = installBackend();
      const row = await openSettings(backend);

      fireEvent.click(row.getByRole("button", { name: /reset to default/ }));

      expect(screen.queryByRole("dialog", { name: "Reset workspace folder" })).toBeNull();
      expect(commandCount(backend, "reset_active_workspace_path")).toBe(0);
    });
  });

  describe("what's new", () => {
    const overlay = () => screen.queryByRole("dialog", { name: "What's new" });

    it("shows the notes once after an update and records the version when they are closed", async () => {
      const backend = installBackend({ last_seen_version: "0.0.9" });
      render(<App />);

      const dialog = await screen.findByRole("dialog", { name: "What's new" });
      expect(dialog.textContent).toContain("Show what changed after an update");
      expect(backend.settings.last_seen_version).toBe("0.0.9");

      fireEvent.keyDown(dialog, { key: "Escape" });
      expect(overlay()).toBeNull();
      await waitFor(() => expect(backend.settings.last_seen_version).toBe(APP_VERSION), { timeout: 3000 });
      expect(overlay()).toBeNull();
      cleanup();

      // The next launch has nothing new to show.
      invokeMock.mockClear();
      render(<App />);
      await waitFor(() => expect(commandCount(backend, "get_workspace_diagnostics")).toBeGreaterThanOrEqual(1));
      expect(overlay()).toBeNull();
    });

    it("stays closed on a fresh install and only records the version", async () => {
      const backend = installBackend();
      expect(backend.settings.last_seen_version).toBeUndefined();
      render(<App />);

      await waitFor(() => expect(backend.settings.last_seen_version).toBe(APP_VERSION), { timeout: 3000 });
      expect(overlay()).toBeNull();
    });

    it("stays closed when this version was already seen", async () => {
      const backend = installBackend({ last_seen_version: APP_VERSION });
      render(<App />);

      await waitFor(() => expect(commandCount(backend, "get_workspace_diagnostics")).toBeGreaterThanOrEqual(1));
      expect(overlay()).toBeNull();
      expect(commandCount(backend, "update_settings")).toBe(0);
    });

    it(":whatsnew opens the notes at any time and Esc closes them", async () => {
      const backend = installBackend({ last_seen_version: APP_VERSION });
      render(<App />);
      await waitFor(() => expect(commandCount(backend, "get_workspace_diagnostics")).toBeGreaterThanOrEqual(1));

      fireEvent.keyDown(document.body, { key: ":", shiftKey: true });
      const input = screen.getByRole("combobox", { name: "Command" });
      fireEvent.change(input, { target: { value: "whatsnew" } });
      fireEvent.keyDown(input, { key: "Enter" });

      const dialog = await screen.findByRole("dialog", { name: "What's new" });
      expect(dialog.textContent).toContain("Show what changed after an update");
      fireEvent.keyDown(dialog, { key: "Escape" });
      expect(overlay()).toBeNull();
      expect(commandCount(backend, "update_settings")).toBe(0);
    });
  });
});
