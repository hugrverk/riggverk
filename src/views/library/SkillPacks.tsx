import { useRef, useState } from "react";
import { FlowMap } from "../../components/overview/FlowMap";
import type { FlowRef } from "../../lib/flowModel";
import { editSelection, packFileStatus, packFlow, packSelection, SPECIALIST, type PackDraft } from "../../lib/skillPacks";
import type { InstallationOverview } from "../../hooks/useInstallationOverview";
import { plural } from "../../lib/plural";
import { Switch } from "../../ui/Switch";
import { TButton } from "../../ui/TButton";
import type { PackLibrary, SkillChoices } from "../../types";

export interface PackEditor {
  bundled: string[];
  initialSource?: string;
  draft: PackDraft | null;
  busy: boolean;
  onDraft: (draft: PackDraft | null) => void;
  onReview: () => void;
  overview?: InstallationOverview;
  onPreviewFiles?: () => void;
}

export function SkillPacks({ editor, choices, packs }: { editor: PackEditor; choices: SkillChoices; packs: PackLibrary }) {
  const [focus, setFocus] = useState<FlowRef>({ type: "source", id: editor.initialSource ?? SPECIALIST });
  const [filter, setFilter] = useState("");
  const [expanded, setExpanded] = useState<string | null>(null);
  const { draft, busy, onDraft } = editor;
  const heading = useRef<HTMLHeadingElement>(null);
  const revision = choices.selection_revision;
  const stale = draft !== null && draft.revision !== revision;
  const selection = packSelection(editor.bundled, choices, packs, stale ? null : draft);
  const { selected, saved, builtIns, presets, personal, references } = selection;
  const destinations = choices.destinations ?? {};
  const model = packFlow(selection, packs, destinations);
  const agent = focus.type === "agent" && model.agents.find(a => a.id === focus.id);
  const source = model.sources.find(s => s.id === focus.id) ?? model.sources.find(s => s.id === SPECIALIST)!;
  const builtIn = builtIns.find(pack => pack.id === source.id);
  const names = builtIn?.names ?? [];
  const openGroup = expanded ?? builtIn?.groups[0]?.label;
  const preset = (next: string[]) => {
    if (!revision) return;
    const enable = next.filter(n => !saved.has(n));
    const disable = [...saved].filter(n => !next.includes(n));
    onDraft(enable.length || disable.length ? { revision, enable, disable } : null);
  };
  const changed = draft ? draft.enable.length + draft.disable.length : 0;
  const files = packFileStatus(editor.overview);
  const choose = (ref: FlowRef) => {
    const edge = ref.type === "edge" && model.edges.find(e => e.id === ref.id);
    setFocus(edge ? { type: "source", id: edge.source } : ref);
    setFilter("");
    setExpanded(null);
  };
  const toggle = (list: string[]) => {
    if (revision && !busy && !stale) onDraft(editSelection(selected, saved, list, revision));
  };
  const matches = names.filter(n => n.includes(filter.trim().toLowerCase()));
  const switches = (list: string[]) => list.map(name => (
    <div key={name} className="pack-choice">
      <code>{name}</code>
      <Switch label={name} checked={selected.has(name)} disabled={busy} onChange={() => toggle([name])} />
    </div>
  ));
  const folders = new Set(Object.values(destinations).flat()).size;
  if (!revision || choices.problem || !choices.destinations || packs.record_problem || stale) {
    return <div className="pack-notice" role="status">
      {stale ? "Skill sources or choices changed. Discard this selection and review again." : "Pack choices unavailable. Check your data folder and reload Library."}
      {draft && <TButton keys={[]} onClick={() => onDraft(null)}>Discard selection</TButton>}
    </div>;
  }
  return (
    <section className="skill-packs" aria-label="Skill selection">
      <div className="pack-heading pack-presets">
        <h3 ref={heading} tabIndex={-1}>Bundled skills <span>{selection.label}</span></h3>
        {presets.map(({ label, skills, active }) => (
          <TButton keys={[]} key={label} disabled={busy || active} onClick={() => preset(skills)}>
            {label} · {skills.length}
          </TButton>
        ))}
      </div>
      <p className="pack-note">Standard includes Base, Frontend, Delivery and selected Specialist groups. Presets keep personal skills, rules and agent roles.</p>
      <div className="pack-layout">
        <div>
          <div className="pack-caption"><span>Sources</span><span>Enabled agents</span></div>
          <FlowMap model={model} selected={focus} onSelect={choose} live={null} liveFiles={0} room={320} />
          <p className="pack-note">{plural(model.agents.length, "agent")} · {plural(folders, "skill folder")}. Select an agent to see its folders.</p>
          <p className="pack-note">Dashed lines show pending changes. Dotted lines show inactive paths.</p>
        </div>
        <div className="pack-inspector">
          {agent ? <>
            <h3>{agent.label}</h3>
            {destinations[agent.id]?.map(folder => <p key={folder}><code>{folder}</code></p>)}
            {agent.status === "active" ? <p>Check the agent page for installed copies. The map shows your selection.</p> : <p>No shared skill folder reaches this agent.</p>}
            {agent.status === "active" && model.sources.map(s => <button key={s.id} type="button" className="pack-choice" onClick={() => choose({ type: "source", id: s.id })}>
              {s.label}<span>{s.total} →</span>
            </button>)}
          </> : <>
            <div className="pack-heading"><h3>{source.label}</h3>
              {builtIn && !filter.trim() && names.length > 0 && <TButton keys={[]} disabled={busy} onClick={() => toggle(names)}>
                {names.every(n => selected.has(n)) ? "Disable" : "Enable"} {source.label}
              </TButton>}
            </div>
            {builtIn ? <>
              <p>{builtIn.description}</p>
              <input type="search" className="lib-input" aria-label="Filter this pack" placeholder="Filter this pack" value={filter}
                onChange={event => setFilter(event.target.value)} />
              {filter.trim() ? <>
                {matches.length > 0 ? <TButton keys={[]} disabled={busy} onClick={() => toggle(matches)}>
                  {matches.every(n => selected.has(n)) ? "Disable" : "Enable"} {matches.length} shown
                </TButton> : <p>No matching skills.</p>}
                {switches(matches)}
              </> : builtIn.groups.map(({ label, skills: available }) => {
                  const count = available.filter(n => selected.has(n)).length;
                  const open = openGroup === label;
                  return <div key={label} className="pack-group">
                    <div className="pack-choice">
                      <button type="button" aria-expanded={open} onClick={() => setExpanded(open ? "" : label)}>
                        {open ? "▾" : "▸"} {label} <span>{count}/{available.length}</span>
                      </button>
                      <Switch label={label} checked={count === available.length} disabled={busy} onChange={() => toggle(available)} />
                    </div>
                    {open && <div className="pack-members">{switches(available)}</div>}
                  </div>;
                })}
              {references.length > 0 && <div className="pack-notice"><b>Optional references to inactive skills</b>
                {references.map(line => <div key={line}>{line}</div>)}
              </div>}
            </> : <><p>{source.state === "fix" ? "This pack needs attention. Check its status below." : "Your pack. Manage its skills in the list below."}</p>{source.notes.map(n => <code key={n}>{n}</code>)}</>}
          </>}
        </div>
      </div>
      <div className={draft || files.review ? "pack-actions pending" : "pack-actions"}>
        <div role="status" aria-atomic="true">
          <b>{selected.size + personal.length} selected</b> · {draft ? changed + " pending" : files.text}
          <p>{selected.size} bundled + {personal.length} personal. {draft ? "Selection not saved." : files.review ? "Review all changes before applying." : "Undo keeps your saved selection."}</p>
        </div>
        {draft ? <><TButton keys={[]} disabled={busy} onClick={() => {
          onDraft(null);
          heading.current?.focus();
        }}>Discard selection</TButton>
          <TButton keys={[]} variant="primary" disabled={busy} onClick={editor.onReview}>Review selection</TButton></> :
          files.review && editor.onPreviewFiles && <TButton keys={[]} disabled={busy} variant="primary" onClick={editor.onPreviewFiles}>Review file changes</TButton>}
      </div>
    </section>
  );
}
