import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { UninstallPlanView } from "../types";
import { UninstallCard } from "./UninstallCard";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

const PLAN: UninstallPlanView = {
  removable: [{ label: "claude rules", path: "~/.claude/CLAUDE.md" }],
  preserved: [{ label: "cursor mcp", path: "~/.cursor/mcp.json" }],
  merged: [],
  edited: [],
  summary: "1 removable, 1 preserved",
  plan_fingerprint: "uninstall-fp",
  preview_token: "uninstall-token",
};

const originalShowModal = HTMLDialogElement.prototype.showModal;
const originalClose = HTMLDialogElement.prototype.close;

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockResolvedValue(PLAN);
  HTMLDialogElement.prototype.showModal = vi.fn(function showModal(this: HTMLDialogElement) {
    this.setAttribute("open", "");
  });
  HTMLDialogElement.prototype.close = vi.fn(function close(this: HTMLDialogElement) {
    this.removeAttribute("open");
    this.dispatchEvent(new Event("close"));
  });
});

afterEach(() => {
  cleanup();
  HTMLDialogElement.prototype.showModal = originalShowModal;
  HTMLDialogElement.prototype.close = originalClose;
});

function renderCard(props: Partial<Parameters<typeof UninstallCard>[0]> = {}) {
  const onApply = vi.fn();
  const utils = render(<UninstallCard dataFolderOk busy={false} onApply={onApply} {...props} />);
  return { onApply, ...utils };
}

describe("UninstallCard", () => {
  it("renders nothing without a valid workspace", () => {
    const { container } = renderCard({ dataFolderOk: false });
    expect(container.firstChild).toBeNull();
  });

  it("tells the uninstall as one row and keeps the preview button for the mouse", () => {
    renderCard();
    const card = screen.getByRole("region", { name: "Uninstall" });
    expect(card.querySelector("dt")!.textContent).toBe("uninstall");
    expect(card.querySelector("dd")!.textContent).toBe("previews first · backed up, rollback-capable");
    expect(card.querySelector("p")).toBeNull();
    expect(within(card).getByRole("button", { name: /preview uninstall/i })).toBeTruthy();
  });

  it("previews first and only applies the reviewed fingerprint and token after confirming", async () => {
    const { onApply } = renderCard();
    fireEvent.click(screen.getByRole("button", { name: /preview uninstall/i }));
    await waitFor(() => expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalled());
    expect(invokeMock).toHaveBeenCalledWith("preview_uninstall");
    expect(onApply).not.toHaveBeenCalled();

    fireEvent.click(within(screen.getByRole("dialog", { hidden: true })).getByRole("button", { name: /uninstall everything/i, hidden: true }));
    expect(onApply).toHaveBeenCalledWith("uninstall-fp", "uninstall-token");
  });

  it("opens the preview when :uninstall asks for it, once", async () => {
    const handled = vi.fn();
    const { rerender } = renderCard();
    rerender(<UninstallCard dataFolderOk busy={false} onApply={vi.fn()} previewRequested onPreviewRequestHandled={handled} />);
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("preview_uninstall"));
    expect(handled).toHaveBeenCalledTimes(1);
    expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalledTimes(1);

    rerender(<UninstallCard dataFolderOk busy={false} onApply={vi.fn()} previewRequested={false} onPreviewRequestHandled={handled} />);
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });

  it("does not open the preview for a request that arrives while a task runs", async () => {
    const handled = vi.fn();
    const { rerender } = renderCard({ busy: true });
    rerender(<UninstallCard dataFolderOk busy onApply={vi.fn()} previewRequested onPreviewRequestHandled={handled} />);
    await waitFor(() => expect(handled).toHaveBeenCalledTimes(1));
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("lists the files it edits and runs with an edit alone", async () => {
    invokeMock.mockResolvedValue({
      ...PLAN,
      removable: [],
      preserved: [],
      edited: [{ label: "Claude settings", path: "/home/u/.claude/settings.json" }],
    } satisfies UninstallPlanView);
    const { onApply } = renderCard();
    fireEvent.click(screen.getByRole("button", { name: /preview uninstall/i }));
    await waitFor(() => expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalled());
    const dialog = screen.getByRole("dialog", { hidden: true });
    expect(within(dialog).getByText("1 file Riggverk's values are taken out of")).toBeTruthy();
    expect(within(dialog).getByText("/home/u/.claude/settings.json")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: /uninstall everything/i, hidden: true }));
    expect(onApply).toHaveBeenCalledWith("uninstall-fp", "uninstall-token");
  });

  it("lists the MCP files whose Playwright entry the uninstall takes out", async () => {
    invokeMock.mockResolvedValue({
      ...PLAN,
      removable: [],
      preserved: [],
      merged: [],
      edited: [
        { label: "Grok Build desktop Playwright configuration", path: "/home/u/.cursor/mcp.json" },
        { label: "Grok Playwright MCP entry", path: "/home/u/.grok/config.toml" },
      ],
    } satisfies UninstallPlanView);
    renderCard();
    fireEvent.click(screen.getByRole("button", { name: /preview uninstall/i }));
    await waitFor(() => expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalled());
    const dialog = screen.getByRole("dialog", { hidden: true });
    expect(within(dialog).getByText("2 files Riggverk's values are taken out of")).toBeTruthy();
    expect(within(dialog).getByText("/home/u/.cursor/mcp.json")).toBeTruthy();
    expect(within(dialog).getByText("/home/u/.grok/config.toml")).toBeTruthy();
    expect(within(dialog).getByRole("button", { name: /uninstall everything/i, hidden: true })).toHaveProperty("disabled", false);
  });

  it("says under each edited file what goes and what comes back, and shows that list open", async () => {
    invokeMock.mockResolvedValue({
      ...PLAN,
      edited: [
        {
          label: "OpenCode config",
          path: "/home/u/.config/opencode/opencode.json",
          details: [
            "~ opencode.json permission (removed; OpenCode's own default rules apply)",
            "~ opencode.json share (restored: your earlier value)",
          ],
        },
        { label: "Claude settings", path: "/home/u/.claude/settings.json" },
      ],
    } satisfies UninstallPlanView);
    renderCard();
    fireEvent.click(screen.getByRole("button", { name: /preview uninstall/i }));
    await waitFor(() => expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalled());
    const dialog = screen.getByRole("dialog", { hidden: true });
    const section = within(dialog).getByText("2 files Riggverk's values are taken out of").closest("details")!;
    expect(section.open).toBe(true);
    const file = within(section).getByText("/home/u/.config/opencode/opencode.json").closest("li")!;
    expect(within(file).getAllByRole("listitem", { hidden: true }).map((line) => line.textContent)).toEqual([
      "~ opencode.json permission (removed; OpenCode's own default rules apply)",
      "~ opencode.json share (restored: your earlier value)",
    ]);
    // A file without lines keeps its one row.
    const plain = within(section).getByText("/home/u/.claude/settings.json").closest("li")!;
    expect(plain.querySelector("ul")).toBeNull();
    // The other lists stay closed.
    expect(within(dialog).getByText("1 file to remove").closest("details")!.open).toBe(false);
  });

  it("runs an uninstall that only takes the attribution values out of settings.json", async () => {
    invokeMock.mockResolvedValue({
      ...PLAN,
      removable: [],
      preserved: [],
      merged: [],
      edited: [{ label: "Claude settings", path: "/home/u/.claude/settings.json" }],
      summary: "0 app-owned file(s) will be removed; 0 file(s) of yours kept; 0 merged config(s) left in place; Riggverk's values are taken out of 1 file(s)",
    } satisfies UninstallPlanView);
    const { onApply } = renderCard();
    fireEvent.click(screen.getByRole("button", { name: /preview uninstall/i }));
    await waitFor(() => expect(HTMLDialogElement.prototype.showModal).toHaveBeenCalled());
    const dialog = screen.getByRole("dialog", { hidden: true });
    expect(within(dialog).getByText(/Riggverk's values are taken out of 1 file\(s\)/)).toBeTruthy();
    expect(within(dialog).queryByText(/left in place$/)).toBeNull();
    fireEvent.click(within(dialog).getByRole("button", { name: /uninstall everything/i, hidden: true }));
    expect(onApply).toHaveBeenCalledWith("uninstall-fp", "uninstall-token");
  });

  it("shows a failing preview in the card", async () => {
    invokeMock.mockRejectedValue(new Error("hash failed"));
    renderCard();
    fireEvent.click(screen.getByRole("button", { name: /preview uninstall/i }));
    expect((await screen.findByRole("status")).textContent).toBe("hash failed");
  });
});
