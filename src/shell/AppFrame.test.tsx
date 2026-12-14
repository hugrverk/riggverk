import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { renderInFrame } from "../test/renderWithShell";
import { RunPanel } from "../components/run/RunPanel";
import { Pane } from "../ui/Pane";
import { useShellState } from "./ShellState";
import type { AppView } from "./views";

afterEach(cleanup);

function press(target: Element | Document, key: string, init: KeyboardEventInit = {}) {
  return fireEvent.keyDown(target, { key, ...init });
}

function Panes({ withInput = false }: { withInput?: boolean }) {
  return (
    <>
      <Pane id="harnesses" title="harnesses" defaultFocus>
        <ul role="listbox" aria-label="Harnesses" tabIndex={0} data-pane-primary="">
          <li role="option" aria-selected="false">a</li>
          <li role="option" aria-selected="false">b</li>
        </ul>
      </Pane>
      <Pane id="surfaces" title="surfaces" scrollable>
        {withInput && <input aria-label="name" />}
        <p>body</p>
      </Pane>
      <Pane id="output" title="output" scrollable>
        <p>log</p>
      </Pane>
    </>
  );
}

describe("AppFrame", () => {
  describe("view keys", () => {
    it("the digits open fixed destinations: Overview 1, the central agents 2-5, History 6, Library 7, Settings 8", () => {
      const onSwitchView = vi.fn<(view: AppView) => void>();
      renderInFrame(<Panes />, { onSwitchView });
      press(document.body, "1");
      expect(onSwitchView).toHaveBeenLastCalledWith("start");
      press(document.body, "2");
      expect(onSwitchView).toHaveBeenLastCalledWith("codex");
      press(document.body, "3");
      expect(onSwitchView).toHaveBeenLastCalledWith("opencode");
      press(document.body, "6");
      expect(onSwitchView).toHaveBeenLastCalledWith("history");
      press(document.body, "7");
      expect(onSwitchView).toHaveBeenLastCalledWith("library");
      press(document.body, "8");
      expect(onSwitchView).toHaveBeenLastCalledWith("settings");
    });

    it("keeps the digits where they are when agents are hidden, and ignores the digit of a hidden agent", () => {
      const onSwitchView = vi.fn<(view: AppView) => void>();
      renderInFrame(<Panes />, { onSwitchView, enabledHarnessIds: ["codex", "claude"] });
      press(document.body, "5");
      expect(onSwitchView).toHaveBeenLastCalledWith("claude");
      press(document.body, "7");
      expect(onSwitchView).toHaveBeenLastCalledWith("library");
      onSwitchView.mockClear();
      // OpenCode (3) is hidden: its digit navigates nowhere and only says so; 9 belongs to nothing and passes through.
      press(document.body, "3");
      expect(screen.getByText("OpenCode is off in Settings")).not.toBeNull();
      expect(press(document.body, "9")).toBe(true);
      expect(onSwitchView).not.toHaveBeenCalled();
    });

    it("says which agent is off for the digit of a disabled agent, and says nothing for an enabled one", () => {
      const onSwitchView = vi.fn<(view: AppView) => void>();
      renderInFrame(<Panes />, { onSwitchView, enabledHarnessIds: ["codex", "opencode", "cursor"] });
      press(document.body, "3");
      expect(screen.queryByText(/is off in Settings/)).toBeNull();
      expect(onSwitchView).toHaveBeenLastCalledWith("opencode");
      press(document.body, "4");
      expect(screen.getByText("Antigravity is off in Settings")).not.toBeNull();
      expect(onSwitchView).toHaveBeenCalledTimes(1);
    });

    it("keeps Library, Settings and History on their digits with all seven agents on; the optional agents have none", () => {
      const onSwitchView = vi.fn<(view: AppView) => void>();
      renderInFrame(<Panes />, {
        onSwitchView,
        enabledHarnessIds: ["codex", "opencode", "cursor", "claude", "copilot", "pi", "kilo"],
      });
      press(document.body, "6");
      expect(onSwitchView).toHaveBeenLastCalledWith("history");
      press(document.body, "7");
      expect(onSwitchView).toHaveBeenLastCalledWith("library");
      press(document.body, "8");
      expect(onSwitchView).toHaveBeenLastCalledWith("settings");
      onSwitchView.mockClear();
      expect(press(document.body, "9")).toBe(true);
      expect(onSwitchView).not.toHaveBeenCalled();
    });

    it("does not switch tabs while typing in a text field", () => {
      const onSwitchView = vi.fn();
      renderInFrame(<Panes withInput />, { onSwitchView });
      const input = screen.getByLabelText("name");
      act(() => input.focus());
      press(input, "2");
      expect(onSwitchView).not.toHaveBeenCalled();
    });

    it("Mod+, opens settings, even from a text field", () => {
      const onSwitchView = vi.fn();
      renderInFrame(<Panes withInput />, { onSwitchView });
      const input = screen.getByLabelText("name");
      act(() => input.focus());
      press(input, ",", { ctrlKey: true });
      expect(onSwitchView).toHaveBeenLastCalledWith("settings");
    });

    it("clicking a sidebar item switches, and clicking the current one re-focuses its default pane", async () => {
      const onSwitchView = vi.fn();
      renderInFrame(<Panes />, { onSwitchView });
      await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("listbox", { name: "Harnesses" })));
      act(() => screen.getByRole("group", { name: "output" }).focus());
      fireEvent.click(screen.getByRole("button", { name: "Overview" }));
      expect(onSwitchView).toHaveBeenLastCalledWith("start");
      await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("listbox", { name: "Harnesses" })));
    });
  });

  describe("pane focus", () => {
    it("h and l are not bound: panes are reached with Tab and the mouse", () => {
      renderInFrame(<Panes />);
      const list = screen.getByRole("listbox", { name: "Harnesses" });
      act(() => list.focus());
      expect(press(list, "l")).toBe(true);
      expect(document.activeElement).toBe(list);
      expect(press(list, "h")).toBe(true);
      expect(document.activeElement).toBe(list);
    });

    it("Escape in a text field returns focus to the pane's primary target", () => {
      renderInFrame(<Panes withInput />);
      const input = screen.getByLabelText("name");
      act(() => input.focus());
      press(input, "Escape");
      expect(document.activeElement).toBe(screen.getByRole("group", { name: "surfaces" }));
    });

    it("focuses the default pane on mount and again after the view changes", async () => {
      const { rerenderFrame } = renderInFrame(<Panes />, { view: "start" });
      await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("listbox", { name: "Harnesses" })));
      rerenderFrame(
        <Pane id="only" title="only" scrollable>
          <p>settings</p>
        </Pane>,
        { view: "settings" },
      );
      await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("group", { name: "only" })));
    });

    it("waits for a pane that mounts late (lazy view) and then focuses it", async () => {
      const { rerenderFrame } = renderInFrame(<p>loading</p>, { view: "library" });
      expect(document.querySelector(".view-area")!.contains(document.activeElement)).toBe(false);
      rerenderFrame(<Panes />, { view: "library" });
      await waitFor(() => expect(document.activeElement).toBe(screen.getByRole("listbox", { name: "Harnesses" })));
    });

    it("never steals focus the user already placed inside the view", async () => {
      const { rerenderFrame } = renderInFrame(<p>loading</p>, { view: "library" });
      const field = document.createElement("input");
      field.setAttribute("aria-label", "late field");
      document.querySelector(".view-area")!.append(field);
      act(() => field.focus());
      rerenderFrame(<Panes />, { view: "library" });
      await act(async () => {
        await Promise.resolve();
      });
      expect(document.activeElement).toBe(field);
    });
  });

  describe("overlays", () => {
    it("uses the typed question mark across layouts and leaves text entry alone", () => {
      renderInFrame(<Panes withInput />);
      const field = screen.getByRole("textbox", { name: "name" });
      expect(press(field, "?", { code: "Minus", shiftKey: true })).toBe(true);
      expect(press(document.body, "_", { code: "Slash", shiftKey: true })).toBe(true);
      expect(screen.queryByRole("dialog")).toBeNull();
      press(document.body, "?", { code: "Minus", shiftKey: true });
      const help = screen.getByRole("dialog", { name: "Keyboard help" });
      press(help, "?", { code: "Minus", shiftKey: true, repeat: true });
      expect(help).toHaveFocus();
      press(help, "?", { code: "Minus", shiftKey: true });
      expect(screen.queryByRole("dialog")).toBeNull();
    });

    it("opens shortcuts from the top bar and restores focus to the clicked button", async () => {
      renderInFrame(<Panes />);
      const trigger = screen.getByRole("button", { name: "Keyboard shortcuts" });
      fireEvent.click(trigger);
      const help = screen.getByRole("dialog", { name: "Keyboard help" });
      expect(help).toHaveFocus();
      press(help, "Escape");
      await waitFor(() => expect(trigger).toHaveFocus());
    });

    it(": and Mod+k open the command line, ? opens help", () => {
      renderInFrame(<Panes />);
      press(document.body, ":", { shiftKey: true });
      expect(screen.getByRole("dialog", { name: "Command line" })).not.toBeNull();
      press(screen.getByRole("combobox", { name: "Command" }), "Escape");
      expect(screen.queryByRole("dialog", { name: "Command line" })).toBeNull();

      press(document.body, "k", { ctrlKey: true });
      expect(screen.getByRole("dialog", { name: "Command line" })).not.toBeNull();
      press(screen.getByRole("combobox", { name: "Command" }), "k", { ctrlKey: true });
      expect(screen.queryByRole("dialog", { name: "Command line" })).toBeNull();

      press(document.body, "?", { shiftKey: true });
      expect(screen.getByRole("dialog", { name: "Keyboard help" })).not.toBeNull();
    });

    it("blocks tab and pane keys while an overlay is open", () => {
      const onSwitchView = vi.fn();
      renderInFrame(<Panes />, { onSwitchView });
      press(document.body, "?", { shiftKey: true });
      const help = screen.getByRole("dialog", { name: "Keyboard help" });
      press(help, "2");
      expect(onSwitchView).not.toHaveBeenCalled();
    });

  });

  describe("error line", () => {
    it("renders a role=alert line and dismisses by button and by Escape", () => {
      const onDismissError = vi.fn();
      renderInFrame(<Panes />, { error: "backups: boom", onDismissError });
      const alert = screen.getByRole("alert");
      expect(alert.className).toContain("error-line");
      expect(alert.textContent).toContain("backups: boom");
      expect(alert.querySelector(".error-line-text")!.textContent).toBe("backups: boom");
      fireEvent.click(within(alert).getByRole("button", { name: "Dismiss error" }));
      expect(onDismissError).toHaveBeenCalledTimes(1);
      press(document.body, "Escape");
      expect(onDismissError).toHaveBeenCalledTimes(2);
    });

    it("renders nothing without an error", () => {
      renderInFrame(<Panes />);
      expect(screen.queryByRole("alert")).toBeNull();
    });
  });

  it("lays out the sidebar beside the top bar and the view area, with a toast and no status bar", () => {
    const { container } = renderInFrame(<Panes />);
    expect(container.querySelector(".app-shell > aside.side")).not.toBeNull();
    expect(container.querySelector(".app-shell > .main > header.bar")).not.toBeNull();
    expect(container.querySelector(".app-shell > .main > .view-area")).not.toBeNull();
    expect(container.querySelector("footer.statusbar")).toBeNull();
    expect(container.querySelector(".app-shell > .toast[role='status']")).not.toBeNull();
  });

  it("keeps the window draggable from the sidebar and the top bar", () => {
    const { container } = renderInFrame(<Panes />);
    expect(container.querySelector("aside.side")!.hasAttribute("data-tauri-drag-region")).toBe(true);
    expect(container.querySelector("header.bar")!.hasAttribute("data-tauri-drag-region")).toBe(true);
  });

  describe("top bar", () => {
    it("Check and Update all call their handlers", () => {
      const onCheck = vi.fn();
      const onUpdateAll = vi.fn();
      renderInFrame(<Panes />, { onCheck, onUpdateAll });
      fireEvent.click(screen.getByRole("button", { name: "Check" }));
      expect(onCheck).toHaveBeenCalledTimes(1);
      fireEvent.click(screen.getByRole("button", { name: "Update all" }));
      expect(onUpdateAll).toHaveBeenCalledTimes(1);
    });

    it("a disabled Update all never runs and says why", () => {
      const onUpdateAll = vi.fn();
      renderInFrame(<Panes />, { onUpdateAll, updateAllDisabled: "Everything Riggverk can update is already up to date." });
      const button = screen.getByRole("button", { name: "Update all" });
      fireEvent.click(button);
      expect(onUpdateAll).not.toHaveBeenCalled();
      expect(button.getAttribute("aria-disabled")).toBe("true");
      expect(button.getAttribute("title")).toBe("Everything Riggverk can update is already up to date.");
      expect(button).toHaveAccessibleDescription("Everything Riggverk can update is already up to date.");
    });

    it("shows the current view in the crumb", () => {
      renderInFrame(<Panes />, { view: "claude" });
      expect(document.querySelector(".bar .crumb")!.textContent).toBe("Riggverk / Claude");
    });
  });

  describe("run dock", () => {
    const running = <RunPanel wsRunning="update all" progress={{ task: "apply_setup", phase: "apply", done: 2, total: 5, file: "~/.codex/AGENTS.md" }} wsLog={null} wsLogCompletedAt={null} />;

    it("shows the run panel under every view, not just the Overview and the agent pages", () => {
      for (const view of ["start", "codex", "history", "library", "settings"] as const) {
        renderInFrame(<Panes />, { view, dock: running });
        const panel = screen.getByRole("region", { name: "Run" });
        expect(within(panel).getByRole("progressbar").getAttribute("aria-valuetext")).toBe("2 of 5");
        // Under the view, outside it.
        expect(document.querySelector(".view-area")!.contains(panel)).toBe(false);
        cleanup();
      }
    });

    it("sits below the view area as its own sibling, so the scrolling content ends above it", () => {
      renderInFrame(<Panes />, { dock: running });
      const dock = document.querySelector(".run-dock")!;
      const viewArea = document.querySelector(".view-area")!;
      expect(dock.parentElement).toBe(viewArea.parentElement);
      expect(viewArea.compareDocumentPosition(dock) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(dock.contains(viewArea)).toBe(false);
      expect(viewArea.querySelector(".run-panel")).toBeNull();
      expect(dock.querySelector(".run-panel")).not.toBeNull();
    });

    it("takes no room while nothing has run", () => {
      renderInFrame(<Panes />, { dock: <RunPanel wsRunning={null} wsLog={null} wsLogCompletedAt={null} /> });
      expect(screen.queryByRole("region", { name: "Run" })).toBeNull();
      expect(document.querySelector(".run-dock")!.childElementCount).toBe(0);
    });
  });

  describe("toast", () => {
    it("shows a notice from the shell instead of the key hints", () => {
      function Notifier() {
        const { notify } = useShellState();
        return <button type="button" onClick={() => notify("Checking every agent again…")}>notify</button>;
      }
      renderInFrame(<Notifier />);
      fireEvent.click(screen.getByRole("button", { name: "notify" }));
      expect(screen.getAllByRole("status").some(node => node.textContent === "Checking every agent again…")).toBe(true);
    });
  });
});
