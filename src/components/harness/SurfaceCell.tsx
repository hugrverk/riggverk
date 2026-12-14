import { useId, type ReactNode } from "react";
import { UI_STATE_LABEL, type UiState } from "../../lib/uiState";
import { StatePill } from "../../ui/StatePill";
import { Switch } from "../../ui/Switch";

export interface SurfaceCellToggle {
  checked: boolean;
  /** Accessible name of the switch. */
  label: string;
  onChange: (next: boolean) => void;
  disabled?: boolean | string;
  /** What the switch also gates ("also mcp"), told under it. */
  note?: string | null;
  /** The words beside the switch; "Manage with Riggverk" when not given. */
  text?: string;
}

export interface SurfaceCellProps {
  label: string;
  path?: string | null;
  /** A reason or count that adds information beyond the surface's path. */
  headline: string | null;
  state: UiState | null;
  /** The pill's words when they differ from the state's own ("Ready to install" for a `ready` surface never installed). */
  stateLabel?: string;
  /** A muted sentence under the headline. */
  note?: string | null;
  /** The surface id, for the page to find the cell. */
  surface: string;
  /** A decision (or anything with detail and actions) takes the whole row. */
  wide?: boolean;
  /** The keys act on this cell. */
  active?: boolean;
  /** Focus or a click landed in the cell: its surface becomes the one the page keys act on. */
  onActivate?: () => void;
  toggle?: SurfaceCellToggle | null;
  /** Further switches of other targets that gate the same surface, after `toggle`. */
  moreToggles?: readonly SurfaceCellToggle[];
  /** Detail under the headline (the rules file, the files in conflict, the Codex keys). */
  children?: ReactNode;
  /** Buttons for the cell's actions. */
  actions?: ReactNode;
}

export function SurfaceCell({
  label,
  path,
  headline,
  state,
  stateLabel,
  note,
  surface,
  wide = false,
  active = false,
  onActivate,
  toggle,
  moreToggles = [],
  children,
  actions,
}: SurfaceCellProps) {
  const baseId = useId();
  const labelId = `${baseId}-label`;
  // A wide cell (a decision) tells the switch last, after the detail and the buttons: the decision comes first.
  const toggles = [...(toggle ? [toggle] : []), ...moreToggles];
  const setting =
    toggles.length > 0 &&
    toggles.map(item => (
      <div className="hp-setting" key={item.label}>
        <span>
          {item.text ?? "Manage with Riggverk"}
          {item.note && <span className="hp-setting-note">{item.note}</span>}
        </span>
        <Switch checked={item.checked} label={item.label} onChange={item.onChange} disabled={item.disabled} />
      </div>
    ));
  return (
    <article
      className="hp-cell hp-surface"
      aria-labelledby={labelId}
      data-surface={surface}
      data-state={state ?? undefined}
      data-active={active || undefined}
      onFocusCapture={onActivate}
      onClickCapture={onActivate}
    >
      <div className="hp-identity">
        <h3 className="hp-lbl" id={labelId}>
          {label}
          {path && <><span className="visually-hidden"> · </span><code>{path}</code></>}
        </h3>
        {state && <StatePill state={state}>{stateLabel ?? UI_STATE_LABEL[state]}</StatePill>}
      </div>
      <div className="hp-detail">
        {headline && <div className="hp-ch"><b>{headline}</b></div>}
        {note && <p className="hp-why">{note}</p>}
        {!wide && setting}
        {children}
        {actions && <div className="hp-acts">{actions}</div>}
        {wide && setting}
      </div>
    </article>
  );
}
