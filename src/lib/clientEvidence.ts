import type { HarnessSkillLoads, SkillSummary } from "../types";
import policy from "./skillInvocation.json";

const maxCharacters = 65536;
const maxLines = 256;
const explicit = new Set(policy.codexExplicit);

type Source = "Global" | "Project" | "MCP" | "Synced" | "Plugin" | "Unknown";
type Description = "Full" | "Shortened" | "Different" | "Name only" | "Likely full" | "Likely shortened" | "Unknown";
type CatalogEntry = Pick<SkillSummary, "name" | "description" | "packState">;
interface Observation {
  source: Source;
  description: Description;
}

function claudeSource(value: string): Source {
  switch (value.toLowerCase()) {
    case "user": return "Global";
    case "project": return "Project";
    case "mcp": return "MCP";
    case "synced": return "Synced";
    case "plugin": return "Plugin";
    default: return "Unknown";
  }
}

// Match the local /context probe's estimate. Rounded token counts cannot prove an exact match.
function claudeDescription(count: string, original?: string): Description {
  if (count.startsWith("<")) return "Name only";
  if (!original) return "Unknown";
  const scale = count.endsWith("k") ? 1000 : count.endsWith("m") ? 1_000_000 : 1;
  const tokens = parseFloat(count.replace(/^~\s*/, "")) * scale;
  return tokens + 10 >= Array.from(original).length / 4 ? "Likely full" : "Likely shortened";
}

function codexDescription(text: string, original?: string): Description {
  if (!text) return "Name only";
  if (!original) return "Unknown";
  if (original === text) return "Full";
  return original.startsWith(text) ? "Shortened" : "Different";
}

// Only known names, fixed labels and aggregate counts leave this function.
export function compareClientEvidence(raw: string, harness: HarnessSkillLoads, selected: ReadonlySet<string>,
  catalog: readonly CatalogEntry[] = []) {
  const tooLarge = { error: "Paste at most 256 lines and 65,536 characters." } as const;
  const invalid = { error: "Unrecognized excerpt. Paste only the requested rows or one skill name per line." } as const;
  if (raw.length > maxCharacters) return tooLarge;
  const lines = raw.split(/\r\n?|\n/, maxLines + 1);
  if (lines.length > maxLines) return tooLarge;
  const rows = lines.map(line => line.trim()).filter(Boolean);
  const claude = harness.harness === "claude" && rows[0] === "### Skills";
  const codex = harness.harness === "codex" && rows[0] === "### Available skills";
  if (claude || codex) rows.shift();

  const installed = new Map(harness.skills.filter(skill => skill.copies.length).map(skill => [skill.name, skill]));
  const known = new Set([...selected, ...installed.keys()]);
  const entries = new Map<string, CatalogEntry | null>();
  for (const skill of catalog) entries.set(skill.name, entries.has(skill.name) ? null : skill);
  const discovered = new Map<string, Observation[]>();
  const outside = new Set<string>();
  const external = new Set<string>();
  const firstPath = new Map<string, string>();
  const severalPaths = new Set<string>();
  let builtIn = false;
  for (const row of rows) {
    let name = row;
    let source: Source = "Unknown";
    let description: Description = "Unknown";
    if (claude) {
      if (/^\|\s*Skill\s*\|\s*Source\s*\|\s*Tokens\s*\|$/.test(row) || /^\|(?:\s*:?-+:?\s*\|){3}$/.test(row)) continue;
      const cells = /^\|\s*([\w.:-]+)\s*\|\s*([\w.-]+)\s*\|\s*((?:[~<]\s*)?\d+(?:\.\d+)?[km]?)\s*\|$/.exec(row);
      if (!cells) return invalid;
      if (cells[2] === "Built-in") {
        builtIn = true;
        continue;
      }
      name = cells[1];
      source = claudeSource(cells[2]);
      description = claudeDescription(cells[3], source === "Global" ? entries.get(name)?.description : undefined);
    } else if (codex) {
      const match = /^- ([\w.:-]+): (?:(.*) )?\(file: ([^()]+\/SKILL\.md)\)$/.exec(row);
      if (!match) return invalid;
      name = match[1];
      const path = match[3];
      if (known.has(name) && !path.endsWith("/" + name + "/SKILL.md")) return invalid;
      if (!firstPath.has(name)) firstPath.set(name, path);
      else if (firstPath.get(name) !== path) severalPaths.add(name);
      if (installed.get(name)?.copies.some(copy => path === copy.path + "/SKILL.md")) source = "Global";
      description = codexDescription(match[2]?.trim() ?? "", entries.get(name)?.description);
    } else if (row.length > 128 || row.split(":").some(part => !/^[a-z0-9][a-z0-9._-]{0,63}$/i.test(part))) {
      return invalid;
    }
    if (source !== "Global" && source !== "Unknown") external.add(name);
    if (!known.has(name)) {
      outside.add(name);
      continue;
    }
    const seen = discovered.get(name) ?? [];
    if (!seen.some(item => item.source === source && item.description === description)) seen.push({ source, description });
    discovered.set(name, seen);
  }
  if (!discovered.size && !outside.size && !builtIn) return invalid;
  const expected: string[] = [];
  const scanOnly: string[] = [];
  for (const [name, skill] of installed) {
    if (discovered.has(name)) continue;
    const entry = entries.get(name);
    if (harness.harness === "codex" && selected.has(name) && explicit.has(name) && entry && !entry.packState
      && skill.copies.length === 1 && skill.copies[0].owner === "aw" && skill.copies[0].current) {
      expected.push(name);
    } else scanOnly.push(name);
  }
  const matches = [...discovered].map(([name, observations]) => {
    const copies = installed.get(name)?.copies.length ?? 0;
    const sources = new Set(observations.map(row => row.source));
    sources.delete("Unknown");
    if (copies) sources.add("Global");
    return { name, copies, observations, collision: sources.size > 1 || copies > 1 || severalPaths.has(name) };
  });
  matches.sort((a, b) => Number(b.collision) - Number(a.collision));
  return {
    installed: installed.size,
    discovered: discovered.size,
    globalMatches: matches.filter(m => m.copies && m.observations.some(o => o.source === "Global")).length,
    unknownSources: matches.filter(m => m.observations.some(o => o.source === "Unknown")).length,
    collisions: matches.filter(m => m.collision).length,
    outside: outside.size,
    external: external.size,
    matches, scanOnly, expected,
    clientOnly: matches.filter(m => !m.copies).map(m => m.name),
  };
}
