import { describe, expect, it } from "vitest";
import { rulesHealth } from "./rulesHealth";

describe("rules health", () => {
  it("measures the effective file and draft separately, including Unicode and mixed line endings", () => {
    expect(rulesHealth("A\r\nB", "\nÅ\n")).toEqual({
      effective: { lines: 4, bytes: 8 },
      refinements: { lines: 2, bytes: 4, nonblank: 1 },
      findings: [],
      limited: false,
    });
    expect(rulesHealth("", "")?.effective).toEqual({ lines: 0, bytes: 0 });
  });

  it("reports only draft references, comparing with previous text and earlier refinements", () => {
    expect(rulesHealth("Use English.\nUse English.", "\n- Use English.\r\nUse English.\nNever use English.")?.findings).toEqual([
      { kind: "duplicate", line: 2, earlier: { source: "base", line: 2 } },
      { kind: "duplicate", line: 3, earlier: { source: "draft", line: 2 } },
      { kind: "opposite", line: 4, earlier: { source: "draft", line: 3 } },
    ]);
  });

  it("requires the same action and case-sensitive arguments for direct opposites", () => {
    expect(rulesHealth("Do not run npm test.", "Run npm Test.\nRun npm test locally.\nAlways run npm test.")?.findings)
      .toEqual([{ kind: "opposite", line: 3, earlier: { source: "base", line: 1 } }]);
    expect(rulesHealth("Use English.", "Always use English.\nUse English\nUse English if requested.")?.findings).toEqual([]);
  });

  it("skips code, comments, examples, headings and quotes", () => {
    const draft = [
      "## Use English.", "Use English.", "===", "> Use English.", "    Use English.",
      "~~~txt", "Use English.", "~~~", "```", "Use English.", "```", "<!--", "Use English.", "-->",
      "## Examples", "Use English.", "## Rules", "Use English.",
    ];
    expect(rulesHealth("Use English.", draft.join("\n"))?.findings.map(item => item.line)).toEqual([draft.length]);
  });

  it("keeps nested headings inside examples until the next peer heading", () => {
    const draft = "## Examples\n### Valid\nUse English.\n### Invalid\nNever use English.\n## Rules\nUse English.";
    expect(rulesHealth("Use English.", draft)?.findings.map(item => item.line)).toEqual([7]);
  });

  it("limits a plain examples label to the following paragraph", () => {
    const draft = "Examples:\n\nUse English.\nNever use English.\n\nUse English.";
    expect(rulesHealth("Use English.", draft)?.findings.map(item => item.line)).toEqual([6]);
  });

  it("resumes checks after inline code and comments without reading commented rules", () => {
    const draft = [
      "<!-- note --> <!--", "Never use tabs.", "-->", "Keep `<!--` intact.", "Never use tabs.",
    ];
    expect(rulesHealth("Use tabs.", draft.join("\n"))?.findings.map(item => item.line)).toEqual([5]);
  });

  it("respects fenced examples with indented markers and inline backticks", () => {
    const draft = ["```markdown", "    ```", "Use tabs.", "  ````", "```foo```", "Use tabs."];
    expect(rulesHealth("Never use tabs.", draft.join("\n"))?.findings.map(item => item.line)).toEqual([6]);
  });

  it("skips negated lists and wrapped conditions but checks the next standalone instruction", () => {
    const draft = "Do not:\n- push to main.\n- deploy the app.\n\nOnly if asked,\npush to main.\n\nPush to main.";
    expect(rulesHealth("Never push to main.\nNever deploy the app.", draft)?.findings.map(item => item.line)).toEqual([8]);
  });

  it("limits diagnostics and skips oversized input", () => {
    const health = rulesHealth("", "Use English.\n".repeat(100));
    expect(health?.limited).toBe(true);
    expect(health?.findings).toHaveLength(8);
    expect(rulesHealth("a".repeat(128 * 1024), "b")).toBeNull();
  });
});
