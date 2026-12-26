import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { SkillDefinitions } from "./SkillDefinitions";
import { SkillSecurity } from "./SkillSecurity";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.resetAllMocks();
});

it("checks only on request, discloses gaps and drops stale results on failure", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({
    skipped: 1,
    copies: [
      { path: "demo", different: true, blocked: false, incomplete: false, findings: [] },
      { path: "limited", different: false, blocked: false, incomplete: true, findings: [] },
      { path: "blocked", different: false, blocked: true, incomplete: false, findings: ["Known malicious file"] },
    ],
  }).mockRejectedValueOnce(new Error("failure"));
  render(<SkillSecurity />);
  expect(invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Check installed skills" }));
  expect(await screen.findByText("Known malicious file")).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("get_skill_security");
  expect(screen.getByRole("status", { name: "Installed skill results" })).toHaveTextContent("1 skipped");
  expect(screen.getByText("Some content could not be checked.")).toBeVisible();
  expect(screen.getByText(/Same SKILL.md, different supporting/)).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Check again" }));
  expect(await screen.findByText(/Check failed/)).toBeVisible();
  expect(screen.queryByText("Known malicious file")).toBeNull();
});

it("previews a signed revision and binds confirmation to its exact contents", async () => {
  const onChanged = vi.fn();
  const current = { builtin: 9, additional: 0, revision: 0, verification_available: true };
  const next = { ...current, revision: 7, additional: 1 };
  vi.mocked(invoke).mockResolvedValueOnce(current)
    .mockResolvedValueOnce({ current, next, added: 1, removed: 0, token: "preview" })
    .mockResolvedValueOnce(next);
  render(<SkillDefinitions onChanged={onChanged} checking={false} />);
  fireEvent.click(screen.getByText("Signed skill definitions"));
  await screen.findByText(/9 built in/);
  const input = screen.getByLabelText("Signed skill list");
  fireEvent.change(input, { target: { files: [{ size: 12, text: async () => "sample" }] } });
  expect(await screen.findByText(/Verified revision 7/)).toBeVisible();
  expect(onChanged).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Apply definitions" }));
  expect(await screen.findByText(/Definitions updated/)).toBeVisible();
  expect(invoke).toHaveBeenCalledWith("apply_skill_definitions", { token: "preview", document: "sample" });
  expect(onChanged).toHaveBeenCalledOnce();
});

it("does not offer Apply for a rejected definition list", async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ builtin: 9, revision: 0, verification_available: true })
    .mockRejectedValueOnce(new Error("invalid"));
  render(<SkillDefinitions onChanged={vi.fn()} checking={false} />);
  fireEvent.click(screen.getByText("Signed skill definitions"));
  await screen.findByText(/9 built in/);
  fireEvent.change(screen.getByLabelText("Signed skill list"), { target: { files: [{ size: 5, text: async () => "other" }] } });
  expect(await screen.findByText(/current definitions are unchanged/)).toBeVisible();
  expect(screen.queryByText("Apply definitions")).toBeNull();
});

it("separates exact bundle matches while keeping indicators and prioritizing blocks", async () => {
  const match = { path: "demo", matches_bundle: true, blocked: false, incomplete: false, different: false, findings: ["Tool permissions"] };
  vi.mocked(invoke).mockResolvedValueOnce({
    skipped: 0,
    copies: [match, { ...match, path: "blocked", blocked: true }, { ...match, path: "partial", incomplete: true },
      { ...match, path: "changed", different: true }],
  });
  render(<SkillSecurity />);
  fireEvent.click(screen.getByRole("button", { name: "Check installed skills" }));
  const summary = await screen.findByText("Matches bundle (1)");
  expect(screen.getByText("Blocked by policy (1)")).toBeVisible();
  expect(screen.getByText("Incomplete (1)")).toBeVisible();
  expect(screen.getByText("Review (1)")).toBeVisible();
  fireEvent.click(summary);
  expect(screen.getByText("demo")).toBeVisible();
  expect(summary.parentElement).toHaveTextContent("Tool permissions");
});
