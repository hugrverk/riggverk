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
  expect(status).toHaveTextContent("Installed 0 · Discovered 1 · Verified 1");
  expect(status).toHaveTextContent("diagnose");
  expect(document.body).not.toHaveTextContent(/omitted|r0|other/);
  paste("unrelated prose");
  expect(status).toHaveTextContent("Unrecognized excerpt");
  expect(document.body).not.toHaveTextContent(/diagnose|unrelated prose/);
  fireEvent.click(screen.getByRole("button", { name: "Clear comparison" }));
  expect(status).toBeEmptyDOMElement();
  expect(field).toHaveFocus();
});
