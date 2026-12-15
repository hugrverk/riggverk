import { invoke } from "@tauri-apps/api/core";
import { useEffect, useRef, useState } from "react";
import { HARNESS_LABELS } from "../../lib/harnessInstallation";
import type { FlowRef } from "../../lib/flowModel";
import { projectFlow, projectProfiles, type ProjectProfile, type ProjectScan } from "../../lib/projectHealth";
import { plural } from "../../lib/plural";
import { TButton } from "../../ui/TButton";
import type { EffectiveSkillLoads, InstallAgent, RulesFileSummary } from "../../types";
import { useDroppedPaths } from "../../views/library/useDroppedPaths";
import { FlowMap } from "./FlowMap";

interface Props {
  agents: InstallAgent[];
  globalRules: RulesFileSummary[] | null;
  loads: EffectiveSkillLoads | null;
  opencodeMajor?: number | null;
  onClose: () => void;
}

const characters = (n: number) => n === 1 ? "1 character" : `${n.toLocaleString("en-US")} characters`;

function GlobalFiles({ profile }: { profile: ProjectProfile }) {
  const { global, complete, globalCount } = profile;
  return <>
    <p>{!global ? "Rules not checked" : global.layout === "absent" ? "No global rules file confirmed" : <code>{global.file}</code>}</p>
    <p>{complete ? plural(globalCount, "skill name") + " on disk" : "Global skill scan incomplete"}</p>
  </>;
}

function AgentFiles({ profile }: { profile: ProjectProfile }) {
  const { id, rules, skills, duplicates } = profile;
  return <>
    <h3>{HARNESS_LABELS[id]}</h3>
    <div className="ov-lbl">Global setup</div>
    <GlobalFiles profile={profile} />
    <div className="ov-lbl">Project rules · {characters(profile.ruleCharacters)}</div>
    {!rules.length && <p>No matching rule files confirmed.</p>}
    {rules.map(r => <p key={r.path}><code>{r.path}</code> · {plural(r.lines, "line")}</p>)}
    {id === "claude" && <p>{rules.some(r => r.imports_agents) && rules.some(r => r.path === "AGENTS.md")
      ? "CLAUDE.md references AGENTS.md. Both files are counted once."
      : "AGENTS.md can be a fallback or an explicit import."} Check /context all in Claude Code.</p>}
    {id === "codex" && <p>A nonempty AGENTS.override.md takes priority in this folder.</p>}
    {id === "opencode" && <p>{profile.directoryIds ? "OpenCode 2 compares folder IDs." : "Comparing declared names. Check your OpenCode version."} Compatibility paths and CLAUDE.md fallback can be disabled.</p>}
    {id === "antigravity" && <p>Rule triggers and skill discovery can differ between App, CLI and IDE.</p>}
    <div className="ov-lbl">Project skills · {characters(profile.skillCharacters)}</div>
    {!skills.length && <p>No matching skills found.</p>}
    {skills.map(s => <div key={s.path} className="project-copy">
      <code>{s.path}</code>
      {duplicates.has(s.name) && <p>Repeated project name · {s.name}</p>}
      {s.copies.length > 0 && <p>Also global · {s.name}{s.copies.map(path => <code key={path}>{path}</code>)}</p>}
    </div>)}
  </>;
}

interface ResultsProps extends Omit<Props, "onClose"> {
  scan: ProjectScan;
  focus: FlowRef | null;
  setFocus: (ref: FlowRef) => void;
}

function Results({ scan, agents, globalRules, loads, opencodeMajor, focus, setFocus }: ResultsProps) {
  const profiles = projectProfiles(scan, agents, globalRules, loads, opencodeMajor);
  const model = projectFlow(scan, profiles);
  const detail = useRef<HTMLDivElement>(null);
  const active = profiles.find(p => p.id === focus?.id) ?? profiles[0];
  const source = focus?.type === "source" ? focus.id : null;
  const overlaps = new Set(profiles.flatMap(p => p.overlaps.map(s => s.name)));
  const select = (ref: FlowRef) => {
    const edge = model.edges.find(e => e.id === ref.id);
    setFocus(edge ? { type: "agent", id: edge.agent } : ref);
    // In a short, stacked layout the entire inspector may be below the fold.
    requestAnimationFrame(() => {
      const panel = detail.current;
      if (panel && panel.getBoundingClientRect().top > window.innerHeight - 160) {
        panel.focus({ preventScroll: true });
        panel.scrollIntoView({ block: "nearest" });
      }
    });
  };
  return <>
    <div className="project-summary" role="status">
      <b>{plural(scan.rules.length, "rule file")} · {plural(scan.skills.length, "project skill")}</b>{" "}
      <span>{plural(overlaps.size, "overlapping name")} · {scan.matches.length === 1 && !scan.more_matches
        ? "1 rule match" : `${scan.matches.length}${scan.more_matches ? "+" : ""} rule matches`}</span>
    </div>
    {scan.skipped.length > 0 && <p className="project-warning">Partial check · Skipped unreadable, linked, unsupported or oversized entries: {scan.skipped.join(", ")}. Counts may be low. A skipped rules file can leave fallback rules unconfirmed.</p>}
    {(!globalRules || profiles.some(p => !p.complete)) && <p>Global data incomplete. Use Check to refresh the comparison.</p>}
    {scan.rules.length === 0 && scan.skills.length === 0 ? (
      <p>{scan.skipped.length ? "No project files could be inspected." : "No supported project files found at this level."}</p>
    ) : <>
      {active ? <div className="project-layout">
        <div>
          <FlowMap model={model} selected={focus ?? { type: "agent", id: active.id }} onSelect={select} live={null} liveFiles={0} room={255} />
          <p>Paths show possible sources for enabled primary agents. Select a source or agent to inspect it. Matching names can refer to different copies.</p>
          <p>Project estimates count rule text, skill names and descriptions before client limits. No imports are followed. Sessions can load different files.</p>
        </div>
        <div className="project-detail" ref={detail} tabIndex={-1} role="region" aria-label="Project files">
          {source === "global" ? profiles.map(profile => <div key={profile.id}>
            <h3>{HARNESS_LABELS[profile.id]}</h3>
            <GlobalFiles profile={profile} />
          </div>) : source ? <>
            <h3>{source === "rules" ? "Project rules" : "Project skills"}</h3>
            {source === "rules" && !scan.rules.length && <p>No project rule files found.</p>}
            {source === "skills" && !scan.skills.length && <p>No project skill files found.</p>}
            {(source === "rules" ? scan.rules : scan.skills).map(file =>
              <p key={file.path}><code>{file.path}</code> · {characters(file.characters)}</p>)}
          </> : <AgentFiles profile={active} />}
        </div>
      </div> : <p>Enable a primary agent to compare project paths.</p>}
      {scan.rules.some(r => r.path === "AGENTS.md") && scan.rules.some(r => r.path === "CLAUDE.md") && <section className="project-matches">
        <h3>AGENTS.md and CLAUDE.md</h3>
        <p>Simple English instructions only. Check both lines before changing an intentional override.</p>
        {!scan.matches.length && <p>No matching instructions found.</p>}
        {scan.matches.map(match => <div key={match.right}>
          <span>{match.opposite ? "Possible contradiction" : "Repeated instruction"}</span>
          <code>AGENTS.md · {match.left}</code><code>CLAUDE.md · {match.right}</code>
        </div>)}
        {scan.more_matches && <p>Showing the first {scan.matches.length} matches.</p>}
      </section>}
    </>}
  </>;
}

export function ProjectHealth({ onClose, ...props }: Props) {
  const [path, setPath] = useState("");
  const [focus, setFocus] = useState<FlowRef | null>(null);
  const [over, setOver] = useState(false);
  const [scan, setScan] = useState<ProjectScan | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => () => { request.current++; }, []);
  const change = (value: string) => {
    request.current++;
    setPath(value);
    setFocus(null);
    setScan(null);
    setError("");
    setBusy(false);
  };
  useDroppedPaths(true, paths => {
    change(paths.length === 1 ? paths[0] : "");
    if (paths.length !== 1) setError("Drop one project folder at a time.");
    input.current?.focus();
  }, setOver);
  const inspect = async () => {
    if (!path.trim() || busy) return;
    if (path !== path.trim()) {
      setError("Remove leading or trailing whitespace from the folder path.");
      return;
    }
    if (path.startsWith("~//")) {
      setError("Use a single slash after ~ in the folder path.");
      return;
    }
    const id = ++request.current;
    setBusy(true);
    setScan(null);
    setError("");
    try {
      const result = await invoke<ProjectScan>("get_project_health", { path });
      if (request.current === id) setScan(result);
    } catch {
      if (request.current === id) setError("Cannot inspect this folder. Use the full path to a readable project folder. Home and linked folders are skipped.");
    } finally {
      if (request.current === id) setBusy(false);
    }
  };

  return <section className="project-health" aria-label="Project health">
    <header className="ov-heading">
      <h2 className="ov-title">Project health</h2>
      <TButton keys={[]} onClick={onClose}>Back to Overview</TButton>
    </header>
    <p id="project-help">Inspect one folder locally. No files are changed. Check and Update all still apply to your global setup.</p>
    <form className={over ? "project-path is-over" : "project-path"} onSubmit={event => { event.preventDefault(); void inspect(); }}>
      <input className="lib-input" ref={input} autoFocus autoComplete="off" spellCheck={false} aria-label="Project folder"
        aria-describedby="project-help" value={path} placeholder="Drop a folder or enter its full path" onChange={event => change(event.target.value)} />
      <TButton keys={[]} variant="primary" onClick={inspect} disabled={!path.trim() || busy}>{busy ? "Inspecting…" : scan ? "Inspect again" : "Inspect folder"}</TButton>
      {!!path && <TButton keys={[]} onClick={() => { change(""); input.current?.focus(); }}>Clear</TButton>}
    </form>
    {error && <p role="alert">{error}</p>}
    {scan && <Results scan={scan} focus={focus} setFocus={setFocus} {...props} />}
    <details className="project-scope" open={!scan}>
      <summary>What gets checked</summary>
      <p>AGENTS.md, AGENTS.override.md, CLAUDE.md, CLAUDE.local.md and GEMINI.md at this level, plus conventional files under .claude and .agents.</p>
      <p>Direct Markdown rules under .agents/rules, .agent/rules and .claude/rules. One skill folder level under .agents/skills, .claude/skills and .opencode/skills.</p>
      <p>No parent search, linked files, config files, command execution or import expansion. Each folder is limited to 128 entries, each file to 128 KiB and each scan to 2 MiB. Results are discarded when you leave this view.</p>
    </details>
  </section>;
}
