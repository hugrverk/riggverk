import type { HarnessSkillLoads } from "../types";

const maxCharacters = 65536;
const maxLines = 256;

// Accept only the Skills excerpts described in scripts/kit_listing_probe.py.
// Keep the result independent of pasted descriptions, paths and unknown names.
export function compareClientEvidence(raw: string, harness: HarnessSkillLoads, selected: ReadonlySet<string>) {
  const tooLarge = { error: "Paste at most 256 lines and 65,536 characters." } as const;
  const invalid = { error: "Unrecognized excerpt. Paste only the requested rows or one skill name per line." } as const;
  if (raw.length > maxCharacters) return tooLarge;
  const lines = raw.split(/\r\n?|\n/, maxLines + 1);
  if (lines.length > maxLines) return tooLarge;
  const rows = lines.map(line => line.trim()).filter(Boolean);
  const claude = harness.harness === "claude" && rows[0] === "### Skills";
  const codex = harness.harness === "codex" && rows[0] === "### Available skills";
  if (claude || codex) rows.shift();

  const installed = new Set(harness.skills.filter(skill => skill.copies.length).map(skill => skill.name));
  const known = new Set([...selected, ...installed]);
  const discovered = new Set<string>();
  for (const row of rows) {
    let name = row;
    if (claude) {
      if (/^\|\s*Skill\s*\|\s*Source\s*\|\s*Tokens\s*\|$/.test(row) || /^\|(?:\s*:?-+:?\s*\|){3}$/.test(row)) continue;
      const cells = /^\|\s*([\w.:-]+)\s*\|\s*([\w.-]+)\s*\|\s*(?:[~<]\s*)?\d+(?:\.\d+)?[km]?\s*\|$/.exec(row);
      if (!cells) return invalid;
      if (cells[2] === "Built-in") continue;
      name = cells[1];
    } else if (codex) {
      const match = /^- ([\w.:-]+): (?:.* )?\(file: ([^()]+\/SKILL\.md)\)$/.exec(row);
      if (!match) return invalid;
      name = match[1];
      if (known.has(name) && !match[2].endsWith(`/${name}/SKILL.md`)) return invalid;
    } else if (row.length > 128 || row.split(":").some(part => !/^[a-z0-9][a-z0-9._-]{0,63}$/i.test(part))) {
      return invalid;
    }
    if (known.has(name)) discovered.add(name);
  }
  if (!discovered.size) return { error: "No selected or installed names matched this excerpt." } as const;
  return {
    installed: installed.size,
    discovered: discovered.size,
    verified: claude || codex ? discovered.size : 0,
    both: [...installed].filter(name => discovered.has(name)),
    scanOnly: [...installed].filter(name => !discovered.has(name)),
    clientOnly: [...selected].filter(name => discovered.has(name) && !installed.has(name)),
  };
}
