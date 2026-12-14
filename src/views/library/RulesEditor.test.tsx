import { cleanup, fireEvent, render } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import type { ComponentProps } from "react";
import { RulesEditor } from "./RulesEditor";

afterEach(cleanup);

it("selects the draft line without exposing text in diagnostics or changing the draft", () => {
  const onChange = vi.fn();
  const entry = {
    id: "rules:test",
    rules: { file: { before: "Use English.", refinements: "" }, conflict: false },
    draft: "\r\n## Mine\r\nNever use English.",
    onChange,
  } as unknown as ComponentProps<typeof RulesEditor>["entry"];
  const view = render(<RulesEditor entry={entry} mode="refinements" onMode={vi.fn()} />);
  const health = view.getByText(/Rules health/).closest("details")!;
  expect(health.textContent).not.toContain("English.");
  fireEvent.click(view.getByText(/Rules health/));
  fireEvent.click(view.getByRole("button", { name: "Draft line 3" }));
  const field = view.getByRole("textbox") as HTMLTextAreaElement;
  expect(document.activeElement).toBe(field);
  expect(field.value.slice(field.selectionStart, field.selectionEnd)).toBe("Never use English.");
  expect(onChange).not.toHaveBeenCalled();
  view.rerender(<RulesEditor entry={{ ...entry, draft: "" }} mode="refinements" onMode={vi.fn()} />);
  expect(health.textContent).not.toContain("Possible contradiction");
});
