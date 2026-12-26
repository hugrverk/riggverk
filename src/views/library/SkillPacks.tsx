import { useLayoutEffect, useRef, useState } from "react";
import { FlowMap } from "../../components/overview/FlowMap";
import type { FlowRef } from "../../lib/flowModel";
import { editSelection, packFileStatus, packFlow, packSelection, SPECIALIST, withSavedChoices, type PackDraft } from "../../lib/skillPacks";
import type { InstallationOverview } from "../../hooks/useInstallationOverview";
import type { EffectiveSkillLoadsState } from "../../hooks/useEffectiveSkillLoads";
import { PRIMARY_AGENTS } from "../../types";
import { ClientEvidence } from "./ClientEvidence";
import { ContextHealth } from "./ContextHealth";
import { AgentSkills, SkillDetail } from "./SkillHealth";
import { plural } from "../../lib/plural";
import { Switch } from "../../ui/Switch";
import { TButton } from "../../ui/TButton";
import type { InstallAgent, PackLibrary, SkillChoices, SkillSummary } from "../../types";

export interface PackEditor {
  bundled: string[];
  initialFocus?: FlowRef;
  draft: PackDraft | null;
  busy: boolean;
  onDraft: (draft: PackDraft | null) => void;
  onReview: () => void;
  overview?: InstallationOverview;
  skillLoads?: EffectiveSkillLoadsState;
  skills?: SkillSummary[];
  onPreviewFiles?: () => void;
}

export function SkillPacks({ editor, choices, packs }: { editor: PackEditor; choices: SkillChoices; packs: PackLibrary }) {
  const [focus, setFocus] = useState<FlowRef>(editor.initialFocus ?? { type: "source", id: SPECIALIST });
  const [budgets, setBudgets] = useState<Partial<Record<InstallAgent, string>>>({});
  const [filter, setFilter] = useState("");
  const [expanded, setExpanded] = useState<string | null>(null);
  const [inspected, setInspected] = useState<string | null>(null);
  const inspector = useRef<HTMLDivElement>(null);
  const { draft, busy, onDraft } = editor;
  const heading = useRef<HTMLHeadingElement>(null);
  const revision = choices.selection_revision;
  const stale = draft !== null && draft.revision !== revision;
  const selection = packSelection(editor.bundled, choices, packs, stale ? null : draft);
  const { selected, saved, builtIns, presets, personal, references } = selection;
  const destinations = choices.destinations ?? {};
  const pending = !!editor.skillLoads?.loading;
  const loads = pending || editor.skillLoads?.error ? null : withSavedChoices(editor.skillLoads?.loads ?? null, selection.disabled);
  const model = packFlow(selection, packs, destinations, loads);
  const catalog = editor.skills?.filter(s => s.packState ? s.packState === "active" : selection.all.includes(s.name)) ?? [];
  const agent = focus.type === "agent" && model.agents.find(a => a.id === focus.id);
  const evidence = agent && !draft && !busy && !pending && !selection.held && !editor.skillLoads?.error
    && PRIMARY_AGENTS.some(id => id === agent.id)
    && editor.skillLoads?.loads?.harnesses.find(h => h.harness === agent.id);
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
  const initialFocus = useRef(focus);
  useLayoutEffect(() => {
    // At small widths the details follow the map, sometimes entirely below the fold.
    const panel = inspector.current;
    if (panel && (focus.type === "agent" || focus !== initialFocus.current) &&
      panel.getBoundingClientRect().top > window.innerHeight - 160) {
      panel.scrollIntoView({ block: "start" });
      panel.focus({ preventScroll: true });
    }
  }, [focus]);
  const choose = (ref: FlowRef) => {
    setInspected(null);
    const edge = ref.type === "edge" && model.edges.find(e => e.id === ref.id);
    setFocus(edge ? { type: "source", id: edge.source } : ref);
    setFilter("");
    setExpanded(null);
  };
  const toggle = (list: string[]) => {
    if (revision && !busy && !stale) onDraft(editSelection(selected, saved, list, revision));
  };
  const matches = names.filter(n => n.includes(filter.trim().toLowerCase()));
  const inspect = (name: string | null) => {
    setInspected(name);
    requestAnimationFrame(() => {
      const panel = inspector.current;
      if (!panel) return;
      const previous = name === null ? [...panel.querySelectorAll<HTMLElement>("[data-skill]")].find(el => el.dataset.skill === inspected) : null;
      const details = previous?.closest("details");
      if (details) details.open = true;
      const target = previous ?? panel;
      target.focus({ preventScroll: true });
      target.scrollIntoView?.({ block: previous ? "nearest" : "start" });
    });
  };
  const skillButton = (name: string) => <button type="button" data-skill={name} aria-label={`Inspect ${name}`} onClick={() => inspect(name)}>
    <code>{name}</code>
  </button>;
  const switches = (list: string[]) => list.map(name => (
    <div key={name} className="pack-choice">
      {skillButton(name)}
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
        <h3 ref={heading} tabIndex={-1}>
          Bundled skills
          <span>{selection.label === "Custom" && "Custom · "}{selected.size} bundled · {personal.length} personal</span>
        </h3>
        <div className="pack-options" role="group" aria-label="Skill presets">
          {presets.map(({ label, skills, active }) => (
            <TButton keys={[]} key={label} pressed={active} disabled={busy || active} onClick={() => preset(skills)}>
              {active && <span aria-hidden="true">✓ </span>}{label} · {skills.length}
            </TButton>
          ))}
        </div>
      </div>
      <p className="pack-note">Standard includes Base, Frontend, Delivery and selected Specialist groups. Presets keep personal skills, rules and agent roles.</p>
      <div className="pack-layout">
        <div>
          <div className="pack-caption"><span>Sources</span><span>Enabled agents</span></div>
          <FlowMap model={model} selected={focus} onSelect={choose} live={null} liveFiles={0} room={320} />
          <p className="pack-note">{plural(model.agents.length, "agent")} · {plural(folders, "skill folder")}. Select an agent to compare context costs or a skill to inspect its files.</p>
          <p className="pack-note">Dashes show pending changes or missing files. Dots mark inactive paths.</p>
        </div>
        <div className="pack-inspector" ref={inspector} tabIndex={-1} role="region" aria-label="Pack details">
          {inspected !== null ? <>
            <TButton keys={[]} onClick={() => inspect(null)}>← {agent ? agent.label : source.label}</TButton>
            <SkillDetail name={inspected} skill={catalog.find(s => s.name === inspected)} selected={selection.effective.has(inspected)}
              agents={model.agents} loads={loads} pending={pending} />
          </> : agent ? <AgentSkills key={agent.id} agent={agent.id} folders={destinations[agent.id] ?? []} selected={selection.effective}
            loads={loads} pending={pending} inspect={inspect} query={filter} onQuery={setFilter}>
            <ContextHealth agent={agent.id} catalog={catalog} selection={selection} draft={!!draft}
              budget={budgets[agent.id] ?? ""} onBudget={value => setBudgets(previous => ({ ...previous, [agent.id]: value }))} />
            {evidence && evidence.folders.length > 0 && evidence.folders.every(folder => !folder.note) &&
              <ClientEvidence key={revision} agent={agent.id} harness={evidence} selected={selection.effective} catalog={catalog} />}
          </AgentSkills> : <>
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
            </> : <><p>{source.state === "fix" ? "This pack needs attention. Check its status below." : "Your pack. Manage its skills in the list below."}</p>
              {source.notes.map(n => <div key={n} className="pack-choice">{personal.some(s => s.name === n) ? skillButton(n) : n}</div>)}</>}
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
