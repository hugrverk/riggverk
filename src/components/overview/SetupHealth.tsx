import { useId, useState } from "react";
import type { EffectiveSkillLoadsState } from "../../hooks/useEffectiveSkillLoads";
import type { FlowRef, FlowSourceData } from "../../lib/flowModel";
import { HARNESS_LABELS } from "../../lib/harnessInstallation";
import { plural } from "../../lib/plural";
import type { SettingsSaveStatus } from "../../lib/settingsDraft";
import { skillInventory } from "../../lib/skillHealth";
import { packSelection } from "../../lib/skillPacks";
import type { InstallAgent, SkillChoices } from "../../types";
import { AgentIcon } from "../../ui/agentIcons";
import { StateMark, type StatePillKind } from "../../ui/StatePill";

interface Props {
  agents: InstallAgent[];
  sources: FlowSourceData;
  choices: SkillChoices | null;
  loads: EffectiveSkillLoadsState;
  pending: boolean;
  saveStatus?: SettingsSaveStatus;
  savedAgents?: InstallAgent[];
  firstInstall: boolean;
  onOpen: (focus: FlowRef) => void;
}

interface AgentCheck {
  id: InstallAgent;
  detail: string;
  state: StatePillKind;
  canInspect: boolean;
}

function report({ agents, sources, choices, loads, pending, saveStatus, savedAgents, firstInstall }: Props):
  { message: string; rows?: AgentCheck[] } {
  if (saveStatus === "error") return { message: "Save settings before checking skill files." };
  if (pending || loads.loading || saveStatus === "pending" || saveStatus === "saving") {
    return { message: "Checking skill files…" };
  }
  const { bundledNames, packs } = sources;
  const destinations = choices?.destinations;
  if (!savedAgents || savedAgents.length !== agents.length || agents.some(id => !savedAgents.includes(id))
    || !bundledNames?.length || !packs || packs.record_problem || !choices || choices.problem || !destinations) {
    return { message: "Saved selection unavailable. Check your settings and data folder." };
  }

  const held = packs.choices?.find(choice => choice.in_use && !packs.skills.some(skill =>
    skill.name === choice.name && skill.pack === choice.pack && skill.state === "active",
  ));
  if (held) return { message: "Replacement unavailable · " + held.name + " · Check " + held.pack + " in Library → Packs." };
  const { effective, selected, personal, label } = packSelection(bundledNames, choices, packs, null);
  const count = selected.size + " bundled" + (personal.length ? " + " + personal.length + " personal" : "");
  const preset = label === "All bundled" ? count : label + " · " + count;
  if (loads.error || !loads.loads) return { message: "Skill files not verified. Use Check to try again." };

  const extra = new Set<string>();
  const describe = (names: string[], title: string) => {
    if (!names.length) return "";
    const sample = names.slice(0, 2).join(", ");
    return names.length + " " + title + " (" + sample + (names.length > 2 ? ", …" : "") + ")";
  };
  const rows = agents.map((id): AgentCheck => {
    const scan = loads.loads?.harnesses.find(h => h.harness === id);
    const check = skillInventory(scan, effective);
    const folders = destinations[id];
    if (!folders || !check.complete) return { id, detail: "Not verified", state: "off", canInspect: !!folders };
    if (!folders.length) return { id, detail: "No install destination", state: "fix", canInspect: true };

    for (const name of check.extra) extra.add(name);
    const missing = firstInstall ? 0 : effective.size - check.found;
    const detail = [
      effective.size ? check.found + "/" + effective.size + " found" : "No skills selected",
      missing && missing + " missing",
      check.attention && check.attention + " to review",
      describe(check.remaining, "disabled on disk"),
      describe(check.extra, "outside selection"),
    ].filter(Boolean).join(" · ");
    const state = check.attention ? "fix" : missing || check.remaining.length ? "ready" : firstInstall ? "tip" : "ok";
    return { id, detail, state, canInspect: true };
  });
  const unverified = rows.filter(row => row.state === "off").length;
  const review = rows.filter(row => row.state === "fix" || row.state === "ready").length;
  const message = [
    preset,
    unverified && unverified + " unverified",
    review && plural(review, "agent") + " to review",
    extra.size && extra.size + " outside selection",
    !unverified && !review && (firstInstall ? "Before installation" : effective.size ? "All selected names found" : "No skills selected"),
  ].filter(Boolean).join(" · ");
  return { message, rows };
}

/** A read-only view of the same saved selection and global scan used by Library. */
export function SetupHealth(props: Props) {
  const [expanded, setExpanded] = useState(false);
  const bodyId = useId();
  const { message, rows } = report(props);
  const open = expanded && !!rows;
  return (
    <section className="ov-cell ov-span3 ov-health" aria-label="Setup health">
      <button type="button" className="ov-fold" aria-disabled={!rows || undefined} aria-expanded={open}
        aria-controls={open ? bodyId : undefined} onClick={() => rows && setExpanded(!expanded)}>
        <span className="ov-lbl">Setup health</span>
        <span className="ov-health-summary">{message}</span>
        {rows && <span className="ov-chev" aria-hidden="true" />}
      </button>
      {open && <div id={bodyId} className="ov-fold-body">
        <p className="ov-note">Global skill files at the last check. Select an agent to inspect its copies in Library. Project and session settings can change what loads.</p>
        <ul className="ov-mini">
          {rows.map(({ id, detail, state, canInspect }) => (
            <li key={id}>
              <button type="button" className="ov-row-link" disabled={!canInspect}
                onClick={() => props.onOpen({ type: "agent", id })}>
                <span><AgentIcon harness={id} size={16} decorative />{HARNESS_LABELS[id]}</span>
                <span className="ov-val"><StateMark state={state} />{detail}</span>
                {canInspect && <span aria-hidden="true">→</span>}
              </button>
            </li>
          ))}
        </ul>
      </div>}
    </section>
  );
}
