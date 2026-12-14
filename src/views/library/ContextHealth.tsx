import { useId } from "react";
import type { packSelection } from "../../lib/skillPacks";
import { listingEstimate } from "../../lib/skillHealth";
import { plural } from "../../lib/plural";
import type { InstallAgent, SkillSummary } from "../../types";

interface Props {
  agent: InstallAgent;
  catalog: SkillSummary[];
  selection: ReturnType<typeof packSelection>;
  draft: boolean;
  budget: string;
  onBudget: (value: string) => void;
}

const count = (value: number) => value.toLocaleString("en-US");

const charactersText = (n: number) => `${count(n)} ${Math.abs(n) === 1 ? "character" : "characters"}`;

function BudgetCheck({ size, budget, onBudget }: Pick<Props, "budget" | "onBudget"> & { size: number }) {
  const message = useId();
  const invalid = !/^\d*$/.test(budget) ? "Use digits only for a valid character count." :
    !Number.isSafeInteger(Number(budget)) ? "Enter a smaller character count." : "";
  const gap = size - Number(budget);
  return <>
    <label className="context-budget">Test budget · characters
      <input className="lib-input" inputMode="numeric" placeholder="Optional"
        value={budget} onChange={event => onBudget(event.target.value)} aria-invalid={!!invalid} aria-describedby={message} />
    </label>
    <p id={message} role="status">{invalid ? invalid : budget === "" ?
      "Try a limit for these entries only. This does not change settings." : gap === 0 ?
        "This selection exactly matches the test budget." :
        `${charactersText(Math.abs(gap))} ${gap > 0 ? "over" : "under"} the test budget.`}</p>
  </>;
}

function clientGuidance(agent: InstallAgent, size: number) {
  if (agent === "claude") return <p>Claude Code shares 1% of the window by default across skills. Less used descriptions can drop first. Check /doctor for contributors and /context for actual usage.</p>;
  if (agent === "codex") return <>
    <p>Codex includes paths and may list names alone. It defaults to 2% of the window and falls back to 8,000 characters if the window is unknown.</p>
    {size > 8000 && <p><strong>Over the fallback.</strong> Codex may shorten descriptions or omit skills.</p>}
    <p>Check /skills and skills.max_context_tokens in Codex.</p>
  </>;
  if (agent === "opencode") return <p>OpenCode 2 can hide skills from automatic matching with metadata.opencode/autoinvoke set to false.</p>;
  return null;
}

export function ContextHealth({ agent, catalog, selection, draft, budget, onBudget }: Props) {
  if (selection.held) {
    const { held } = selection;
    const source = "in_use" in held ? "the replacement" : "the source";
    return <p>Context health unavailable. Check {source} for {held.name} in {held.pack}.</p>;
  }
  const personal = selection.personal.map(s => s.name);
  const estimate = (bundled: Iterable<string>) => {
    const names = new Set([...bundled, ...personal]);
    const skills = catalog.filter(s => names.has(s.name));
    if (skills.length !== names.size || new Set(skills.map(s => s.name)).size !== names.size) return null;
    return listingEstimate(agent, skills);
  };
  const current = estimate(selection.selected);
  if (!current) return <p>Context health unavailable. Some selected sources are missing or ambiguous.</p>;
  const { characters, missing, repeated, explicit, largest } = current;
  const saved = draft ? estimate(selection.saved) : null;
  const delta = saved && characters - saved.characters;
  const rows = selection.presets.map(preset => ({
    label: preset.label, active: preset.active, value: preset.active ? characters : estimate(preset.skills)?.characters,
  }));
  if (selection.label === "Custom") rows.unshift({ label: "Custom", active: true, value: characters });
  const max = Math.max(1, ...rows.map(row => row.value ?? 0));
  return <details className="skill-context">
    <summary>Context health · {charactersText(characters)}</summary>
    {draft && <p role="status">{delta === null ? "Draft · saved estimate unavailable" :
      `Draft · ${delta > 0 ? "+" : ""}${charactersText(delta)} vs saved`}</p>}
    <div className="pack-caption">Listing estimate · characters</div>
    <ul className="context-costs">
      {rows.map(({ label, active, value }) =>
        <li key={label} aria-current={active ? "true" : undefined}>
          <span>{label}</span>
          <span className="context-track" aria-hidden="true">
            <span style={{ width: `${100 * (value ?? 0) / max}%` }} />
          </span>
          <span>{value === undefined ? "Unknown" : count(value)}</span>
        </li>)}
    </ul>
    <p>Selected names and descriptions, including personal skills. Paths, formatting, other sources and skill bodies are excluded. Session usage can differ.</p>
    {explicit > 0 && <p>{plural(explicit, "explicit-only skill")} excluded from automatic matching.</p>}
    <BudgetCheck size={characters} budget={budget} onBudget={onBudget} />
    {clientGuidance(agent, characters)}
    {!!largest.length && <>
      <div className="pack-caption">Largest entries · characters</div>
      <ul className="context-costs">
        {largest.map(entry => <li key={entry.name}><code>{entry.name}</code><span>{count(entry.size)}</span></li>)}
      </ul>
    </>}
    {!!missing.length && <p>Missing descriptions · {missing.join(", ")}</p>}
    {repeated.map(group => <p key={group[0]}>Same description · {group.join(", ")}</p>)}
  </details>;
}
