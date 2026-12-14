import { useId } from "react";
import { dirtyTabAriaLabel } from "../lib/editorGuards";
import { BEST_EFFORT_LABEL, DEFAULT_ENABLED_HARNESS_IDS, supportTier } from "../lib/harnessInstallation";
import type { InstallAgent } from "../types";
import { VIEW_DIGITS, visibleViews, type AppView, type ViewDef } from "./views";
import { AgentIcon } from "../ui/agentIcons";
import { RuneMark } from "../ui/RuneMark";
import type { AppUpdate } from "../hooks/useAppUpdate";
import { UpdateConsentCard, UpdateFootLink } from "./AppUpdate";

export interface SidebarProps {
  view: AppView;
  libraryDirty: boolean;
  settingsErrored: boolean;
  /** Agents shown in the sidebar. Defaults to the central three. */
  enabledHarnessIds?: readonly InstallAgent[];
  /** Items waiting for a decision per agent (`decideCountsByHarness`); agents without any show no badge. */
  decideCounts?: Partial<Record<InstallAgent, number>>;
  /** App version, shown in the brand row. */
  version?: string;
  /** Backups on disk; null while unknown. */
  backupCount?: number | null;
  /** When the installation status was last fetched; null before the first check. */
  checkedAt?: Date | null;
  /** The app update (consent card, "New: <version>"); absent or off: nothing shows. */
  update?: AppUpdate;
  onSwitchView: (view: AppView) => void | Promise<void>;
}

/** 24-hour "15:42", the way the foot line shows it. */
export function formatCheckedAt(date: Date): string {
  return date.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit", hour12: false });
}

/**
 * 200px text sidebar: the brand row below the macOS traffic lights (the top 52px stay clear and drag the window),
 * Overview, the enabled primary agents, the enabled best-effort agents under their own quiet label, then History /
 * Library / Settings. Each destination has a fixed digit key
 * (`VIEW_DIGITS`: it does not move when an agent is turned off) that shows only as `aria-keyshortcuts` and tooltip.
 * The current item draws a 2px hairline
 * (`::before`, scaleY). Markers: the count of decisions waiting per agent (read out as the item's description), a dot on Library (unsaved edits) and
 * Settings (failed autosave). Agents that are turned off are not listed at all; they only appear (dashed) in the
 * Overview flow map, which leads to Settings. The `shell-chrome` class is the focus hook the review panes use to tell that focus sits in the shell chrome.
 */
export function Sidebar({
  view,
  libraryDirty,
  settingsErrored,
  enabledHarnessIds = DEFAULT_ENABLED_HARNESS_IDS,
  decideCounts = {},
  version,
  backupCount = null,
  checkedAt = null,
  update,
  onSwitchView,
}: SidebarProps) {
  const baseId = useId();
  const defs = visibleViews(enabledHarnessIds);
  const overview = defs.filter(def => def.id === "start");
  const agents = defs.filter(def => def.harness !== undefined && supportTier(def.harness) === "primary");
  const bestEffort = defs.filter(def => def.harness !== undefined && supportTier(def.harness) === "best_effort");
  const workspace = defs.filter(def => def.id !== "start" && def.harness === undefined);

  const item = (def: ViewDef) => {
    const dirty = (def.id === "library" && libraryDirty) || (def.id === "settings" && settingsErrored);
    const decide = def.harness ? (decideCounts[def.harness] ?? 0) : 0;
    const decideId = `${baseId}-${def.id}-decide`;
    const shortcut = VIEW_DIGITS[def.id];
    return (
      <button
        key={def.id}
        type="button"
        className="nav"
        aria-current={view === def.id ? "page" : undefined}
        aria-label={dirtyTabAriaLabel(dirty, def.label)}
        aria-describedby={decide > 0 ? decideId : undefined}
        aria-keyshortcuts={shortcut}
        title={shortcut ? `${def.label} (${shortcut})` : def.label}
        onClick={() => void onSwitchView(def.id)}
      >
        {def.harness && <AgentIcon harness={def.harness} decorative />}
        <span className="nav-label" aria-hidden="true">{def.label}</span>
        {decide > 0 && (
          <>
            <span className="nb" aria-hidden="true">{String(decide).padStart(2, "0")}</span>
            <span id={decideId} className="visually-hidden">{decide} to decide</span>
          </>
        )}
        {dirty && <span className="mark" aria-hidden="true" />}
      </button>
    );
  };

  return (
    <aside className="side shell-chrome" data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region>
        <b data-tauri-drag-region>
          <RuneMark className="brand-mark" />
          Riggverk
        </b>
      </div>
      <nav aria-label="Main navigation">
        {overview.map(item)}
        {agents.length > 0 && (
          <>
            <div className="nl" aria-hidden="true">Agents</div>
            <div role="group" aria-label="Agents">
              {agents.map(item)}
            </div>
          </>
        )}
        {bestEffort.length > 0 && (
          <>
            <div className="nl" aria-hidden="true">{BEST_EFFORT_LABEL}</div>
            <div role="group" aria-label={`${BEST_EFFORT_LABEL} agents`}>
              {bestEffort.map(item)}
            </div>
          </>
        )}
        <div className="nl" aria-hidden="true">Workspace</div>
        <div role="group" aria-label="Workspace">
          {workspace.map(item)}
        </div>
      </nav>
      {update && <UpdateConsentCard update={update} />}
      <div className="foot" data-tauri-drag-region>
        {version && (
          <span>
            {version}
            {update?.available && (
              <>
                {" · "}
                <UpdateFootLink update={update} />
              </>
            )}
          </span>
        )}
        {backupCount !== null && <span>{backupCount} backup{backupCount === 1 ? "" : "s"}</span>}
        {checkedAt && <span>checked {formatCheckedAt(checkedAt)}</span>}
      </div>
    </aside>
  );
}
