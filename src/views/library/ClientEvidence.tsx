import { useId, useRef, useState } from "react";
import { compareClientEvidence } from "../../lib/clientEvidence";
import { HARNESS_LABELS } from "../../lib/harnessInstallation";
import type { HarnessSkillLoads, InstallAgent } from "../../types";

interface ClientEvidenceProps {
  agent: InstallAgent;
  harness: HarnessSkillLoads;
  selected: ReadonlySet<string>;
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

function Comparison({ agent, harness, selected }: ClientEvidenceProps) {
  const hint = useId();
  const field = useRef<HTMLInputElement>(null);
  const [comparison, setResult] = useState<{ scan: HarnessSkillLoads; result: ComparisonResult } | null>(null);
  const pasteOnly = () => setResult({ scan: harness, result: { error: "This field accepts paste only. Copy the skill list, then paste it here." } });
  const result = comparison?.scan === harness ? comparison.result : null;
  const diagnostic = agent === "claude" ? "the /context table starting with ### Skills"
    : agent === "codex" ? "the ### Available skills section with (file: …/name/SKILL.md) rows" : null;

  return <details className="skill-context client-evidence">
    <summary>Client evidence</summary>
    <p id={hint}>Paste one skill name per line from {HARNESS_LABELS[agent]}{diagnostic && `, or paste only ${diagnostic}`}.
      {" "}Exclude prompts, settings and secrets. Comparison stays in memory. Only selected or scanned names count.</p>
    <input ref={field} className="lib-input" aria-label="Paste client skills" aria-describedby={hint}
      placeholder="Paste client skills here" value="" autoComplete="off" spellCheck={false}
      onBeforeInput={event => { event.preventDefault(); pasteOnly(); }}
      onDrop={event => { event.preventDefault(); pasteOnly(); }}
      onChange={pasteOnly} onPaste={event => {
        event.preventDefault();
        setResult({ scan: harness, result: compareClientEvidence(event.clipboardData.getData("text/plain"), harness, selected) });
      }} />
    <p>Installed counts global files by name. Discovered counts names in your list.
      {(agent === "claude" || agent === "opencode") && " MCP servers can supply skills outside the scanned folders. A matching name alone cannot identify its source."}
      {" "}{diagnostic ? "Verified counts those with a diagnostic row in your excerpt." : "Name lists cannot verify diagnostic entries."}
      {" "}Riggverk cannot confirm which copy ran or whether a skill ran at all.</p>
    <div role="status" aria-atomic="true">
      {result && ("error" in result ? <p>{result.error}</p> :
        <strong>Installed {result.installed} · Discovered {result.discovered} · Verified {result.verified}</strong>)}
    </div>
    {result && !("error" in result) && <>
      <Names label="In both" names={result.both} />
      <Names label="No global copy observed" names={result.clientOnly} />
      <Names label="On disk, absent from excerpt" names={result.scanOnly} />
    </>}
    {result && <button className="tbtn" type="button" onClick={() => {
      setResult(null);
      field.current?.focus();
    }}>Clear comparison</button>}
  </details>;
}
