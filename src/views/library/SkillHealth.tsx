import type { FlowAgent } from "../../lib/flowModel";
import { HARNESS_LABELS } from "../../lib/harnessInstallation";
import { copyState, folderCheck, invocation, listingEstimate, needsReview, skillInventory } from "../../lib/skillHealth";
import { plural } from "../../lib/plural";
import type { EffectiveSkillLoads, InstallAgent, SkillLoad, SkillSummary } from "../../types";

interface HealthProps {
  loads: EffectiveSkillLoads | null;
  pending: boolean;
}

function Paths({ load, complete, agent }: { load: SkillLoad; complete: boolean; agent: InstallAgent }) {
  return <ul className="skill-paths">
    {load.copies.map((copy, i) => <li key={copy.path}>
      <code>{copy.path}</code>
      {load.copies.length > 1 && complete && load.winner !== null && <span>{load.winner === i ? "First in search order" : "Lower priority"}</span>}
      {(copy.folder === "antigravity_cli" || copy.folder === "antigravity_shared_cli") && <span>CLI only</span>}
      {copy.folder === "antigravity_legacy_ide" && <span>Legacy IDE folder</span>}
      {agent === "antigravity" && copy.folder === "agents" && <span>App and CLI fallback · excludes the IDE</span>}
      {copy.original && <span>Original import</span>}
      {copy.kept && <span>Personal edits kept</span>}
    </li>)}
  </ul>;
}

export function SkillDetail({ name, skill, selected, agents, loads, pending }: HealthProps & {
  name: string;
  skill?: SkillSummary;
  selected: boolean;
  agents: FlowAgent[];
}) {
  return <>
    <h3>{name}</h3>
    <p>{skill?.packName ?? (skill ? "Bundled" : "Outside this selection")} · {selected ? "Selected" : "Not selected"}</p>
    {skill?.description && <p>{skill.description}</p>}
    <div className="pack-caption">Skill health</div>
    {agents.length === 0 && <p>No agents enabled.</p>}
    {agents.map(agent => {
      const harness = loads?.harnesses.find(h => h.harness === agent.id);
      const { byName, complete } = folderCheck(harness);
      const load = byName.get(name);
      return <div key={agent.id} className="skill-copy">
        <div className="pack-heading"><b>{agent.label}</b>
          <span>{pending ? "Checking…" : copyState(load, complete, agent.id)}</span>
        </div>
        {skill && <p>{invocation(agent.id, name, !!skill.packState)}{!skill.packState && load?.copies.some(copy => copy.kept)
          ? " · Kept files may use a different policy." : ""}</p>}
        {agent.status === "missing" && <p>No install destination.</p>}
        {load && <Paths load={load} complete={complete} agent={agent.id} />}
        {load?.flags.includes("plain_mention_ambiguous") && <p>Several copies match the same $name.</p>}
        {load?.flags.includes("precedence_unknown") && <p>Priority depends on the client or version.</p>}
        {load?.flags.includes("winner_nondeterministic") && <p>OpenCode 1.x may load either copy.</p>}
      </div>;
    })}
    <p>Policy comes from the source. Files show global copies found at the last check. Project and session settings can override them.</p>
  </>;
}

function ContextEstimate({ agent, skills }: { agent: InstallAgent; skills: SkillSummary[] }) {
  const { characters, missing, repeated, explicit } = listingEstimate(agent, skills);
  return <details className="skill-context">
    <summary>Listing estimate · {characters.toLocaleString("en-US")} characters</summary>
    <p>Selected names and descriptions before client limits. File paths, other sources and skill bodies are excluded.</p>
    {explicit > 0 && <p>{plural(explicit, "explicit-only skill")} excluded from automatic matching.</p>}
    {agent === "codex" && <p>Codex may list only names and paths. Its default budget is 2% of the context window, or 8,000 characters if unknown. Check /skills and skills.max_context_tokens.</p>}
    {agent === "claude" && <p>Claude Code defaults to 1% of the context window. Check /context for actual usage and /skill-doctor for rarely used skills.</p>}
    {agent === "opencode" && <p>OpenCode 2 can hide a skill from automatic matching with metadata.opencode/autoinvoke set to false.</p>}
    {!!missing.length && <p>Missing descriptions · {missing.join(", ")}</p>}
    {repeated.map(group => <p key={group[0]}>Same description · {group.join(", ")}</p>)}
  </details>;
}

export function AgentSkills({ agent, folders, selected, skills, loads, pending, inspect, query, onQuery }: HealthProps & {
  agent: InstallAgent;
  folders: string[];
  selected: ReadonlySet<string>;
  skills: SkillSummary[];
  inspect: (name: string) => void;
  query: string;
  onQuery: (value: string) => void;
}) {
  const harness = pending ? undefined : loads?.harnesses.find(h => h.harness === agent);
  const check = skillInventory(harness, selected);
  const priority = (name: string) => {
    const load = check.byName.get(name);
    if (!load) return check.complete ? 1 : 2;
    return check.complete && needsReview(load, agent) ? 0 : 2;
  };
  const names = [...selected].sort((a, b) => priority(a) - priority(b));
  const { found, attention, remaining, extra } = check;
  const filter = query.toLowerCase().trim();
  const matches = (name: string) => name.toLowerCase().includes(filter);
  const rows = (items: string[]) => items.filter(matches).map(name => {
    const load = check.byName.get(name);
    const state = pending ? "Checking…" : copyState(load, check.complete, agent);
    return <button key={name} data-skill={name} className="pack-choice" type="button" aria-label={`Inspect ${name} · ${state}`} onClick={() => inspect(name)}>
      <code>{name}</code><span>{state}</span>
    </button>;
  });
  return <>
    <div className="pack-caption">Skill health</div>
    <h3>{HARNESS_LABELS[agent]}</h3>
    {folders.map(folder => <code key={folder}>{folder}</code>)}
    {!folders.length && <p>No shared skill folder reaches this agent.</p>}
    <p>{pending ? "Checking global folders…" : !harness ? "Skill files not verified." : !check.complete ? "Some folders could not be checked."
      : `${found} of ${names.length} selected names found in global folders.`}{attention > 0 && ` ${attention} to check.`}</p>
    {!!remaining.length && <p>{plural(remaining.length, "disabled skill")} still on disk.</p>}
    {!!extra.length && <p>{plural(extra.length, "other name")} outside your selection. Expand the list below to inspect the files.</p>}
    {harness?.folders.map(folder => folder.note && <p key={folder.folder}>{folder.path} · {folder.note}</p>)}
    {skills.length === names.length && names.length > 0 && <ContextEstimate agent={agent} skills={skills} />}
    <input type="search" className="lib-input" aria-label="Filter skill health" placeholder="Filter skills" value={query} onChange={event => onQuery(event.target.value)} />
    {!names.some(matches) && !extra.some(matches) && !remaining.some(matches) && <p>No matching skills.</p>}
    {remaining.some(matches) && <>
      <div className="pack-caption">Disabled · still on disk</div>
      {rows(remaining)}
      <div className="pack-caption">Selected</div>
    </>}
    {rows(names)}
    {extra.some(matches) && <details className="skill-context" open={!!filter}>
      <summary>Other names on disk · {extra.filter(matches).length}</summary>
      {rows(extra)}
    </details>}
  </>;
}
