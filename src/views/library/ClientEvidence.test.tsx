import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import { ClientEvidence } from "./ClientEvidence";

afterEach(cleanup);

it("prevents paste insertion, replaces results and clears the local comparison", () => {
  render(<ClientEvidence agent="codex" selected={new Set(["diagnose"])}
    harness={{ harness: "codex", folders: [{ folder: "agents", path: "skills", exists: true }], skills: [] }} />);
  fireEvent.click(screen.getByText("Client evidence"));
  const field = screen.getByRole("textbox", { name: "Paste client skills" });
  const paste = (text: string) => fireEvent.paste(field, { clipboardData: { getData: () => text } });
  expect(paste("### Available skills\n- diagnose: omitted (file: r0/diagnose/SKILL.md)\n- other: (file: r1/other/SKILL.md)")).toBe(false);
  expect(field).toHaveValue("");
  const status = screen.getByRole("status");
  expect(status).toHaveTextContent("Installed 0 · Matched 1 · Global matches 0");
  expect(status).toHaveTextContent("Source unknown for 1");
  expect(screen.getByText("No global copy observed · diagnose")).toBeVisible();
  expect(document.body).not.toHaveTextContent(/omitted|r0|other/);
  paste("not-in-catalog");
  expect(status).toHaveTextContent("Matched 0");
  expect(screen.getByText(/1 unique name hidden/)).toBeVisible();
  expect(document.body).not.toHaveTextContent("not-in-catalog");
  paste("unrelated prose");
  expect(status).toHaveTextContent("Unrecognized excerpt");
  expect(field).toBeInvalid();
  expect(field).toHaveAccessibleDescription(/Unrecognized excerpt/);
  expect(document.body).not.toHaveTextContent(/diagnose|unrelated prose/);
  fireEvent.click(screen.getByRole("button", { name: "Clear comparison" }));
  expect(status).toBeEmptyDOMElement();
  expect(field).toBeValid();
  expect(field).toHaveFocus();
});

it("keeps the matching name visible and groups a long list of unreported names", () => {
  const names = ["diagnose", "handoff", "frontend-design", "implementation-plan", "retro"];
  render(<ClientEvidence agent="codex" selected={new Set(names)} harness={{
    harness: "codex", folders: [{ folder: "agents", path: "skills", exists: true }],
    skills: names.map(name => ({
      name, flags: [], winner: 0, copies: [{ folder: "agents", path: name, hash: "one", owner: "aw", current: true }],
    })),
  }} />);
  fireEvent.click(screen.getByText("Client evidence"));
  fireEvent.paste(screen.getByRole("textbox"), { clipboardData: { getData: () => "diagnose" } });
  expect(screen.getByText("diagnose")).toBeVisible();
  const summary = screen.getByText("On disk, absent from excerpt · 4");
  expect(screen.getByRole("status")).not.toContainElement(summary);
  expect(summary.closest("details")).not.toHaveAttribute("open");
  fireEvent.click(summary);
  expect(screen.getByText(/handoff, frontend-design/)).toBeVisible();
});

it("removes results after a selection change without clearing them on equivalent renders", () => {
  const harness = { harness: "codex" as const, folders: [], skills: [] };
  const panel = (names: string[]) => <ClientEvidence agent="codex" selected={new Set(names)} harness={harness} />;
  const { rerender } = render(panel(["diagnose", "handoff"]));
  fireEvent.click(screen.getByText("Client evidence"));
  fireEvent.paste(screen.getByRole("textbox"), { clipboardData: { getData: () => "handoff" } });
  rerender(panel(["handoff", "diagnose"]));
  expect(screen.getByText(/No global copy observed/)).toBeVisible();
  rerender(panel(["diagnose"]));
  expect(screen.queryByText(/No global copy observed/)).toBeNull();
});

it("explains the paste-only field on drop without displaying the dropped text", () => {
  render(<ClientEvidence agent="codex" selected={new Set(["diagnose"])}
    harness={{ harness: "codex", folders: [], skills: [] }} />);
  fireEvent.click(screen.getByText("Client evidence"));
  const field = screen.getByRole("textbox");
  expect(fireEvent.drop(field, { dataTransfer: { getData: () => "dropped text" } })).toBe(false);
  expect(screen.getByRole("status")).toHaveTextContent(/paste only/i);
  expect(field).toHaveValue("");
  expect(document.body).not.toHaveTextContent("dropped text");
});
