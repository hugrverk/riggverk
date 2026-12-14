import { effectiveRulesText } from "./rulesText";

type Reference = { source: "draft" | "base"; line: number };
type Finding = { kind: "duplicate" | "opposite"; line: number; earlier: Reference };

const MAX_FINDINGS = 8;
const MAX_LENGTH = 128 * 1024;
const excluded = /[`<>|:;!?]|\.\s|\b(?:if|unless|except|when|not|never)\b/i;
const imperative = /^(?:add|allow|answer|ask|avoid|be|check|cite|commit|delete|deploy|edit|follow|include|keep|prefer|print|push|read|reply|require|respond|return|run|save|show|skip|speak|test|use|verify|write)\s+\S/i;

function measure(text: string) {
  const breaks = text.match(/\r\n?|\n/g)?.length ?? 0;
  const lines = breaks + (text && !/[\r\n]$/.test(text) ? 1 : 0);
  return { lines, bytes: new TextEncoder().encode(text).length };
}

/** Recognise only simple, standalone instructions. Keep the original argument case and punctuation. */
function* instructions(text: string) {
  let fence = "";
  let comment = false;
  let exampleDepth = 0;
  let exampleParagraph: "pending" | "active" | null = null;
  const lines = text.split(/\r\n?|\n/);
  for (const [index, raw] of lines.entries()) {
    const line = raw.trim();
    if (fence) {
      if (line.startsWith(fence) && /^(?:`+|~+)$/.test(line)) fence = "";
      continue;
    }
    if (comment || line.includes("<!--")) {
      comment = !line.includes("-->");
      continue;
    }
    if (exampleParagraph && line) exampleParagraph = "active";
    if (exampleParagraph === "active" && !line) exampleParagraph = null;
    const marker = /^(`{3,}|~{3,})/.exec(line);
    if (marker) {
      fence = marker[1];
      continue;
    }
    const depth = /^(#{1,6})\s/.exec(line)?.[1].length;
    if (depth) {
      exampleParagraph = null;
      if (!exampleDepth || depth <= exampleDepth) exampleDepth = /\bexamples?\b/i.test(line) ? depth : 0;
      continue;
    }
    if (/^(?:for )?examples?:$/i.test(line)) exampleParagraph = "pending";
    if (exampleDepth || exampleParagraph || /^(?: {4}| *\t)/.test(raw) || /^(?:=+|-+)\s*$/.test(lines[index + 1] ?? "")) continue;
    const instruction = line.replace(/^(?:[-*+]|\d+[.)])\s+/, "");
    const action = instruction.replace(/^(?:always|never|do not|don't)\s+/i, "");
    if (action.length > 300 || !imperative.test(action) || excluded.test(action)) continue;
    const negative = /^(?:never|do not|don't)\s+/i.test(instruction);
    yield { line: index + 1, instruction, negative, key: action[0].toLowerCase() + action.slice(1).replace(/\.$/, "") };
  }
}

/** Only draft lines can raise findings. Return references, never the text being compared. */
export function rulesHealth(before: string, draft: string) {
  if (before.length + draft.length > MAX_LENGTH) return null;
  const effective = measure(effectiveRulesText({ before }, draft));
  const nonblank = draft.split(/\r\n?|\n/).filter(line => line.trim()).length;
  const refinements = { ...measure(draft.replace(/\r\n/g, "\n")), nonblank };
  const findings: Finding[] = [];
  const exact = new Map<string, Reference>();
  const positive = new Map<string, Reference>();
  const negative = new Map<string, Reference>();
  for (const source of ["base", "draft"] as const) {
    for (const item of instructions(source === "base" ? before : draft)) {
      const duplicate = exact.get(item.instruction);
      const opposite = (item.negative ? positive : negative).get(item.key);
      const earlier = duplicate ?? opposite;
      if (source === "draft" && earlier) {
        if (findings.length === MAX_FINDINGS) return { effective, refinements, findings, limited: true };
        findings.push({ kind: duplicate ? "duplicate" : "opposite", line: item.line, earlier });
      }
      const ref = { source, line: item.line };
      exact.set(item.instruction, ref);
      (item.negative ? negative : positive).set(item.key, ref);
    }
  }
  return { effective, refinements, findings, limited: false };
}
