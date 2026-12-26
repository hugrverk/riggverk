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
    {profile.levels.length > 1 && <p>From project root to working folder</p>}
    <ol className="project-chain">
      {profile.levels.map(level => <li key={level.folder}>
        <b>{level.folder || "Project root"}</b>
        {!level.rules.length && <p>No matching rule files confirmed.</p>}
        {level.rules.map(r => <p key={r.path}><code>{r.path}</code> · {plural(r.lines, "line")}</p>)}
        {level.excluded.map(r => <p key={r.path}><code>{r.path}</code> · {r.reason}</p>)}
      </li>)}
    </ol>
    {id === "claude" && <p>{rules.some(r => r.imports_agents && rules.some(other => other.path === r.path.replace(/CLAUDE\.md$/, "AGENTS.md")))
      ? "CLAUDE.md references AGENTS.md. Both files are counted once."
      : "By default, Claude uses AGENTS.md as a fallback across the whole chain."} Check /context all in Claude Code.</p>}
    {id === "codex" && <p>Each folder can supply one file. A nonempty AGENTS.override.md wins there. Deeper guidance comes last.</p>}
    {id === "opencode" && <p>{profile.directoryIds ? "OpenCode 2 compares folder IDs. Explicit settings can change priority." : "Comparing declared names. Check your OpenCode version."} Compatibility paths and CLAUDE.md fallback can be disabled.</p>}
    {id === "antigravity" && <p>Rule triggers and skill discovery can differ between App, CLI and IDE.</p>}
    <div className="ov-lbl">Project skills · {characters(profile.skillCharacters)}</div>
    {!skills.length && <p>No matching skills found.</p>}
    {skills.map(s => <div key={s.path} className="project-copy">
      <code>{s.path}</code>
      {duplicates.has(s.name) && <p>Repeated project name · {s.name}</p>}
      {s.copies.length > 0 && <p>Also global · {s.name}{s.copies.map(path => <code key={path}>{path}</code>)}</p>}
      {(duplicates.has(s.name) || s.copies.length > 0) && profile.priority && (
        <p>{profile.priority.get(s.name) === s.path ? "First among scanned copies" : <>Lower priority than <code>{profile.priority.get(s.name)}</code></>}</p>
      )}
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
  const rulePaths = profiles.map(p => ({ label: HARNESS_LABELS[p.id], paths: new Set(p.rules.map(r => r.path)) }));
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
      <p>{scan.skipped.length ? "No project files could be inspected." : "No supported project files found along this path."}</p>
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
      {scan.rules.length > 1 && <section className="project-matches">
        <h3>Rule comparisons</h3>
        <p>Simple English instructions across scanned files. Agents listed below could read both lines. Check for intentional overrides.</p>
        {!scan.matches.length && <p>No matching instructions found.</p>}
        {scan.matches.map(match => {
          const shared = rulePaths.filter(p => p.paths.has(match.left_path) && p.paths.has(match.right_path));
          return <div key={match.right_path + ":" + match.right}>
            <span>{match.opposite ? "Possible contradiction" : "Repeated instruction"}
              <small>{shared.map(p => p.label).join(", ") || "No shared agent confirmed"}</small>
            </span>
            <code>{match.left_path} · {match.left}</code><code>{match.right_path} · {match.right}</code>
          </div>;
        })}
        {scan.more_matches && <p>Showing the first {scan.matches.length} matches.</p>}
      </section>}
    </>}
  </>;
}

export function ProjectHealth({ onClose, ...props }: Props) {
  const [path, setPath] = useState("");
  const [workingDir, setWorkingDir] = useState("");
  const [focus, setFocus] = useState<FlowRef | null>(null);
  const [over, setOver] = useState(false);
  const [scan, setScan] = useState<ProjectScan | null>(null);
  const [error, setError] = useState<{ field: "root" | "working" | "scan"; message: string } | null>(null);
  const [busy, setBusy] = useState(false);
  const request = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => () => { request.current++; }, []);
  const change = (value: string, subfolder = "") => {
    request.current++;
    setPath(value);
    setWorkingDir(subfolder);
    setFocus(null);
    setScan(null);
    setError(null);
    setBusy(false);
  };
  useDroppedPaths(true, paths => {
    change(paths.length === 1 ? paths[0] : "");
    if (paths.length !== 1) setError({ field: "root", message: "Drop one project folder at a time." });
    input.current?.focus();
  }, setOver);
  const inspect = async () => {
    if (!path.trim() || busy) return;
    if (path !== path.trim()) {
      setError({ field: "root", message: "Remove leading or trailing whitespace from the folder path." });
      return;
    }
    if (path.startsWith("~//")) {
      setError({ field: "root", message: "Use a single slash after ~ in the folder path." });
      return;
    }
    if (workingDir && (workingDir.split("/").length > 16 || workingDir.split("/").some(part =>
      !part || part.trim() !== part || part.endsWith(".") || /[\\:]/.test(part) || part.toLowerCase() === ".git"))) {
      setError({ field: "working", message: "Enter a relative working folder such as packages/web, up to 16 levels deep. Use / between folders." });
      return;
    }
    const id = ++request.current;
    setBusy(true);
    setScan(null);
    setError(null);
    try {
      const result = await invoke<ProjectScan>("get_project_health", workingDir ? { path, workingDir } : { path });
      if (request.current === id) setScan(result);
    } catch {
      if (request.current === id) setError({ field: "scan", message: "Cannot inspect this path. Check that the project and working folder exist and are readable. Home and linked folders are excluded." });
    } finally {
      if (request.current === id) setBusy(false);
    }
  };

  return <section className="project-health" aria-label="Project health">
    <header className="ov-heading">
      <h2 className="ov-title">Project health</h2>
      <TButton keys={[]} onClick={onClose}>Back to Overview</TButton>
    </header>
    <p id="project-help">Choose a project root. Add a working folder to inspect each level down to it. This check is read-only.</p>
    <form className={over ? "project-path is-over" : "project-path"} onSubmit={event => { event.preventDefault(); void inspect(); }}>
      <label>Project folder
        <input className="lib-input" ref={input} autoFocus autoComplete="off" spellCheck={false}
          aria-invalid={error?.field === "root" || undefined}
          aria-describedby={error && error.field !== "working" ? "project-help project-error" : "project-help"}
          value={path} placeholder="Drop a folder or enter its full path" onChange={event => change(event.target.value)} />
      </label>
      <label>Working folder (optional)
        <input className="lib-input" autoComplete="off" spellCheck={false} aria-invalid={error?.field === "working" || undefined}
          aria-describedby={error && error.field !== "root" ? "project-help project-error" : "project-help"}
          placeholder="packages/web" value={workingDir} onChange={event => change(path, event.target.value)} />
      </label>
      <button type="submit" className="tbtn tbtn-primary" aria-disabled={!path.trim() || busy}>
        <span className="tbtn-label">{busy ? "Inspecting…" : scan ? "Inspect again" : "Inspect folder"}</span>
      </button>
      {!!(path || workingDir) && <TButton keys={[]} onClick={() => { change(""); input.current?.focus(); }}>Clear</TButton>}
    </form>
    {error && <p id="project-error" role="alert">{error.message}</p>}
    {scan && <Results scan={scan} focus={focus} setFocus={setFocus} {...props} />}
    <details className="project-scope" open={!scan}>
      <summary>What gets checked</summary>
      <p>AGENTS.md, AGENTS.override.md, CLAUDE.md, CLAUDE.local.md and GEMINI.md at each level, plus conventional files under .claude and .agents.</p>
      <p>Direct Markdown rules under .agents/rules, .agent/rules and .claude/rules. One skill folder level under .agents/skills, .claude/skills and .opencode/skills.</p>
      <p>No search above the root or in sibling folders. Links, configuration and imported files are skipped. Use / for up to 16 subfolders. Limits are 128 entries per directory, 1,024 entries per scan, 128 KiB per file and 2 MiB total. Leaving clears the results. Update all still applies to your global setup.</p>
    </details>
  </section>;
}
