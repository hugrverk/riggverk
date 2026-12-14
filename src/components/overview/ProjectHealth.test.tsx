import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { ProjectHealth } from "./ProjectHealth";
import type { ProjectScan } from "../../lib/projectHealth";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("../../views/library/useDroppedPaths", () => ({ useDroppedPaths: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

const props = { agents: ["codex" as const], globalRules: null, loads: null, onClose: vi.fn() };
const empty: ProjectScan = { rules: [], skills: [], matches: [], more_matches: false, skipped: [] };

it("waits for explicit inspection, clears stale results and ignores superseded work", async () => {
  let finish!: (value: ProjectScan) => void;
  vi.mocked(invoke).mockReturnValueOnce(new Promise<ProjectScan>(resolve => { finish = resolve; }))
    .mockResolvedValueOnce({ ...empty, skipped: ["AGENTS.md"] });
  render(<ProjectHealth {...props} />);
  const path = screen.getByRole("textbox", { name: "Project folder" });
  const button = screen.getByRole("button", { name: "Inspect folder" });
  fireEvent.change(path, { target: { value: "~/first" } });
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(button);
  expect(invoke).toHaveBeenCalledWith("get_project_health", { path: "~/first" });
  fireEvent.change(path, { target: { value: "~/next" } });
  fireEvent.click(button);
  await screen.findByText(/Partial check/);
  await act(async () => finish(empty));
  expect(screen.getByText(/Partial check/)).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  expect(screen.queryByText(/Partial check/)).toBeNull();
  expect(path).toHaveFocus();
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("does not display raw filesystem errors or keep stale results after a failed rescan", async () => {
  vi.mocked(invoke).mockResolvedValueOnce(empty).mockRejectedValueOnce(new Error("private diagnostic"));
  render(<ProjectHealth {...props} />);
  fireEvent.change(screen.getByRole("textbox"), { target: { value: "~/folder" } });
  fireEvent.click(screen.getByText("Inspect folder"));
  fireEvent.click(await screen.findByText("Inspect again"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Cannot inspect");
  expect(screen.queryByText(/private diagnostic|No supported project files/)).toBeNull();
});
