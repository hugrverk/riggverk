import { useId, useRef, useState } from "react";
import { compareClientEvidence } from "../../lib/clientEvidence";
import { HARNESS_LABELS } from "../../lib/harnessInstallation";
import type { HarnessSkillLoads, InstallAgent, SkillSummary } from "../../types";

interface ClientEvidenceProps {
  agent: InstallAgent;
  harness: HarnessSkillLoads;
  selected: ReadonlySet<string>;
  catalog?: readonly SkillSummary[];
}

function Names({ label, names }: { label: string; names: string[] }) {
  if (!names.length) return null;
  if (names.length <= 3) return <p>{label} · {names.join(", ")}</p>;
  return <details>
    <summary>{label} · {names.length}</summary>
    <p>{names.join(", ")}</p>
  </details>;
}

export function ClientEvidence(props: ClientEvidenceProps) {
  // A new Set with the same names is common on unrelated pack renders.
  const scope = JSON.stringify([props.agent, ...[...props.selected].sort()]);
  return <Comparison key={scope} {...props} />;
}

type ComparisonResult = ReturnType<typeof compareClientEvidence> | { error: string };

function Comparison({ agent, harness, selected, catalog }: ClientEvidenceProps) {
  const hint = useId();
  const status = useId();
  const field = useRef<HTMLInputElement>(null);
  const [comparison, setResult] = useState<{ scan: HarnessSkillLoads; result: ComparisonResult } | null>(null);
  const pasteOnly = () => setResult({ scan: harness, result: { error: "This field accepts paste only. Copy the skill list, then paste it here." } });
  const result = comparison?.scan === harness ? comparison.result : null;
  const invalid = !!result && "error" in result;
  const diagnostic = agent === "claude" ? "the /context table starting with ### Skills"
    : agent === "codex" ? "the ### Available skills section with (file: …/name/SKILL.md) rows" : null;

  return <details className="skill-context client-evidence">
    <summary>Client evidence</summary>
    <p id={hint}>Paste one skill name per line from {HARNESS_LABELS[agent]}{diagnostic && `, or paste only ${diagnostic}`}.
      {" "}Exclude prompts, settings and secrets. Only known names and summary data stay in memory.</p>
    <input ref={field} className="lib-input" aria-label="Paste client skills" aria-invalid={invalid || undefined}
      aria-describedby={invalid ? `${hint} ${status}` : hint}
      placeholder="Paste client skills here" value="" autoComplete="off" spellCheck={false}
      onBeforeInput={event => { event.preventDefault(); pasteOnly(); }}
      onDrop={event => { event.preventDefault(); pasteOnly(); }}
      onChange={pasteOnly} onPaste={event => {
        event.preventDefault();
        setResult({ scan: harness, result: compareClientEvidence(event.clipboardData.getData("text/plain"), harness, selected, catalog) });
      }} />
    <p>Installed counts global names. Matched counts selected or installed names in the excerpt.
      {" "}A name alone cannot identify the source or prove a skill ran.</p>
    <div id={status} role="status" aria-atomic="true">
      {result && ("error" in result ? <p>{result.error}</p> :
        <strong>Installed {result.installed} · Matched {result.discovered} · Global matches {result.globalMatches}
          {result.unknownSources > 0 && ` · Source unknown for ${result.unknownSources}`}</strong>)}
    </div>
    {result && !("error" in result) && <>
      {result.discovered === 0 && <p>No names matched this selection or the global scan.</p>}
      {result.outside > 0 && <p>Outside selection and scan · {result.outside} unique {result.outside === 1 ? "name" : "names"} hidden</p>}
      {result.external > 0 && <p>Reported as project, plugin, synced or MCP · {result.external}</p>}
      {result.matches.length > 0 && <details open={result.matches.length <= 3}>
        <summary>Matched skills · {result.matches.length}
          {result.collisions > 0 && ` · Multiple sources for ${result.collisions}`}</summary>
        <p>Global matches require an installed name and a user source or matching global path.
          {agent === "claude" && " Description estimates use rounded token counts."}</p>
        <ul className="evidence-list">
          {result.matches.map(({ name, observations, copies, collision }) => <li key={name}>
            <div><code>{name}</code><span>{copies ? "Installed" : "No global copy"}</span></div>
            {observations.map(({ source, description }) =>
              <span key={source + description}>{source === "Unknown" ? "Source unknown" : source} · {description === "Unknown" ? "Description unknown" : description}</span>)}
            {collision && <strong>Multiple sources · check which copy applies</strong>}
          </li>)}
        </ul>
      </details>}
      <Names label="No global copy observed" names={result.clientOnly} />
      <Names label="On disk, absent from excerpt" names={result.scanOnly} />
      <Names label="Expected absence · explicit invocation" names={result.expected} />
    </>}
    {result && <button className="tbtn" type="button" onClick={() => {
      setResult(null);
      field.current?.focus();
    }}>Clear comparison</button>}
  </details>;
}
