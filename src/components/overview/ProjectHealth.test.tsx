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
const empty: ProjectScan = { folders: [""], rules: [], skills: [], matches: [], more_matches: false, skipped: [] };

it("keeps the working folder inside the selected project and clears it on a root change", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ ...empty, folders: ["", "apps", "apps/web"],
    rules: ["AGENTS.md", "apps/web/AGENTS.override.md"].map(path =>
      ({ path, bytes: 42, characters: 42, lines: 4, nonempty: true, imports_agents: false })),
    matches: [{ left_path: "AGENTS.md", right_path: "apps/web/AGENTS.override.md", left: 2, right: 3, opposite: true }],
  });
  render(<ProjectHealth {...props} />);
  const root = screen.getByLabelText("Project folder");
  const working = screen.getByLabelText(/Working folder/);
  fireEvent.change(root, { target: { value: "~/repo" } });
  fireEvent.change(working, { target: { value: "../elsewhere" } });
  fireEvent.click(screen.getByText("Inspect folder"));
  expect(screen.getByRole("alert")).toHaveTextContent("relative working folder");
  expect(working).toBeInvalid();
  expect(working).toHaveAccessibleDescription(/relative working folder/);
  expect(root).toBeValid();
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.change(working, { target: { value: "apps/web" } });
  expect(working).toBeValid();
  fireEvent.click(screen.getByText("Inspect folder"));
  expect(await screen.findByText("apps/web/AGENTS.override.md · 3")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("get_project_health", { path: "~/repo", workingDir: "apps/web" });
  fireEvent.change(root, { target: { value: "~/other" } });
  expect(working).toHaveValue("");
  expect(screen.queryByText("Rule comparisons")).toBeNull();
});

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
  expect(screen.queryByText(/No supported project files/)).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Clear" }));
  expect(screen.queryByText(/Partial check/)).toBeNull();
  expect(path).toHaveFocus();
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("does not display raw filesystem errors or keep stale results after a failed rescan", async () => {
  vi.mocked(invoke).mockResolvedValueOnce(empty).mockRejectedValueOnce(new Error("private diagnostic"));
  render(<ProjectHealth {...props} />);
  fireEvent.change(screen.getByRole("textbox", { name: "Project folder" }), { target: { value: "~/folder" } });
  fireEvent.click(screen.getByText("Inspect folder"));
  fireEvent.click(await screen.findByText("Inspect again"));
  expect(await screen.findByRole("alert")).toHaveTextContent("Cannot inspect");
  expect(screen.queryByText(/private diagnostic|No supported project files/)).toBeNull();
});

it("keeps the selected agent on recheck and resets it for another project", async () => {
  const scan = { ...empty, rules: [
    { path: "AGENTS.md", bytes: 42, characters: 42, lines: 4, nonempty: true, imports_agents: false },
    { path: "CLAUDE.md", bytes: 24, characters: 24, lines: 2, nonempty: true, imports_agents: true },
  ], matches: [{ left_path: "AGENTS.md", right_path: "CLAUDE.md", left: 2, right: 2, opposite: true }] };
  vi.mocked(invoke).mockResolvedValue(scan);
  render(<ProjectHealth {...props} agents={["codex", "claude"]} />);
  const path = screen.getByRole("textbox", { name: "Project folder" });
  fireEvent.change(path, { target: { value: "~/first" } });
  fireEvent.click(screen.getByText("Inspect folder"));
  fireEvent.click(await screen.findByRole("button", { name: /^Claude,/ }));
  fireEvent.click(screen.getByText("Inspect again"));
  expect(await screen.findByRole("heading", { name: "Claude" })).toBeVisible();
  expect(screen.getByText(/CLAUDE.md references AGENTS.md/)).toBeVisible();
  expect(screen.getByRole("status")).toHaveTextContent(/0 project skills 0 overlapping names · 1 rule match$/);
  fireEvent.click(screen.getByRole("button", { name: "Project skills, 0 files" }));
  expect(screen.getByText("No project skill files found.")).toBeVisible();
  fireEvent.change(path, { target: { value: "~/second" } });
  fireEvent.click(screen.getByText("Inspect folder"));
  expect(await screen.findByRole("heading", { name: "Codex" })).toBeVisible();
});

it("does not claim a refused global rules file is missing", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ ...empty, rules: [
    { path: "AGENTS.md", bytes: 42, characters: 42, lines: 4, nonempty: true, imports_agents: false },
  ] });
  render(<ProjectHealth {...props} globalRules={[{
    surface: "codex_rules", label: "Codex rules", file: "~/.codex/AGENTS.md", layout: "absent",
    reason: "Linked file", editable: false, conflict: null, malformed: null, refinement_lines: 0,
  }]} />);
  fireEvent.change(screen.getByRole("textbox", { name: "Project folder" }), { target: { value: "~/project" } });
  fireEvent.click(screen.getByText("Inspect folder"));
  expect(await screen.findByText("No global rules file confirmed")).toBeVisible();
});

it("rejects ambiguous whitespace before requesting a project scan", () => {
  render(<ProjectHealth {...props} />);
  fireEvent.change(screen.getByRole("textbox", { name: "Project folder" }), { target: { value: "~/folder " } });
  fireEvent.click(screen.getByText("Inspect folder"));
  expect(screen.getByRole("alert")).toHaveTextContent(/whitespace/);
  expect(invoke).not.toHaveBeenCalled();
});
