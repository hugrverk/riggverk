import { useEffect, useMemo, useRef, useState, type CSSProperties, type KeyboardEvent } from "react";
import { flowLayout, type FlowLayout } from "../../lib/flowLayout";
import {
  highlightOf,
  itemText,
  lineWeight,
  resolveRef,
  sameRef,
  type FlowAgent,
  type FlowEdge,
  type FlowModel,
  type FlowRef,
  type FlowSource,
} from "../../lib/flowModel";
import { useMotion } from "../../lib/motion";
import type { InstallAgent } from "../../types";
import { AgentGlyph } from "../../ui/agentIcons";
import { cx } from "../../ui/tone";
import { useFlowPulses } from "./useFlowPulses";

export interface FlowMapProps {
  model: FlowModel;
  selected: FlowRef | null;
  /** A click or Enter on a node or a curve; the owner toggles the selection. */
  onSelect: (ref: FlowRef) => void;
  /** The agent whose file the running task is writing, and how many files of it are written so far. */
  live: InstallAgent | null;
  liveFiles: number;
  /** The height the map may grow into (`useFlowRoom`); 0 keeps it as tall as its rows need. */
  room?: number;
}

const FALLBACK_WIDTH = 480;
const BADGE_SIZE = 8;

/** The width of an element, kept current. Without a ResizeObserver (a test renderer) it stays at the fallback. */
export function useElementWidth(ref: { current: HTMLElement | null }): number {
  const [width, setWidth] = useState(FALLBACK_WIDTH);
  useEffect(() => {
    const element = ref.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const read = () => {
      const next = element.getBoundingClientRect().width;
      if (next > 0) setWidth(next);
    };
    read();
    const observer = new ResizeObserver(read);
    observer.observe(element);
    return () => observer.disconnect();
  }, [ref]);
  return width;
}

function truncate(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function sourceDescription(source: FlowSource): string {
  if (source.accessibleLabel) return source.accessibleLabel;
  const kind = source.kind === "pack" ? "skill pack" : source.kind === "base" ? "base" : "yours";
  if (source.kind === "base" && source.subtitle && source.items.length) {
    return [source.label, source.subtitle, ...source.items.filter(item => item.key !== "skills").map(itemText)].join(", ");
  }
  const total = source.subtitle ? `, ${source.subtitle}` : source.total > 0 ? `, ${source.total} ${source.total === 1 ? "item" : "items"}` : "";
  return `${source.label}, ${kind}${total}${source.state === "fix" ? ", held" : ""}`;
}

function keyActivates(event: KeyboardEvent, activate: () => void) {
  if (event.key === "Enter" || event.key === " ") {
    event.preventDefault();
    activate();
  }
}

/**
 * Sources on the left, the agents on the right, a cubic curve from each source to each agent it reaches. At rest the
 * curves already say something: their weight is the number of items that flow, a dashed one waits for an update, a
 * faint glow marks the agents the newest update wrote to. Hover or focus lights a node with its curves and puts the
 * counts on them; Enter or a click selects (the inspector then shows it); curves draw in once, when the map first
 * appears. The agent a run is writing is marked live and gets travelling dots. Nodes are real tab stops with
 * `role="button"`; the curves are for the pointer, and everything they say is in the inspector of their two ends.
 * The map is as wide as its column and grows into the height it is given (`room`): its rows open up and, past the old
 * fixed size, its text and nodes grow a little (`flowLayout`).
 */
export function FlowMap({ model, selected, onSelect, live, liveFiles, room = 0 }: FlowMapProps) {
  const wrapRef = useRef<HTMLDivElement>(null);
  const svgRef = useRef<SVGSVGElement>(null);
  const width = useElementWidth(wrapRef);
  const layout = useMemo(() => flowLayout(model, width, room), [model, width, room]);
  const motion = useMotion();
  // Curves draw in when the map first appears and not on later renders: decided once.
  const [intro] = useState(() => motion === "full");
  const [pointed, setPointed] = useState<FlowRef | null>(null);
  const [focused, setFocused] = useState<FlowRef | null>(null);

  const current = useMemo(() => resolveRef(model, selected), [model, selected]);
  const active = resolveRef(model, pointed) ?? resolveRef(model, focused) ?? current;
  const highlight = useMemo(() => highlightOf(model, active), [model, active]);

  const pulseSignature = model.edges.map(edge => edge.id).join(",") + `@${layout.width}x${layout.height}`;
  useFlowPulses(svgRef, live, motion === "full", pulseSignature);

  const bind = (ref: FlowRef) => ({
    onMouseEnter: () => setPointed(ref),
    onMouseLeave: () => setPointed(null),
    onClick: () => onSelect(ref),
  });
  const bindNode = (ref: FlowRef) => ({
    ...bind(ref),
    tabIndex: 0,
    role: "button" as const,
    "aria-pressed": sameRef(current, ref),
    onFocus: () => setFocused(ref),
    onBlur: () => setFocused(null),
    onKeyDown: (event: KeyboardEvent) => keyActivates(event, () => onSelect(ref)),
  });

  const edgeClass = (edge: FlowEdge) =>
    cx(
      "flow-ln",
      `is-${edge.status}`,
      edge.glow && "has-glow",
      intro && edge.status === "ok" && "draw",
      live === edge.agent && edge.status !== "ghost" && "live",
      highlight?.edges.has(edge.id) && "hl",
      current?.type === "edge" && current.id === edge.id && "sel",
    );

  const sourceLabels = useMemo(() => Object.fromEntries(model.sources.map(source => [source.id, source.label])), [model.sources]);
  const agentLabels = useMemo(() => Object.fromEntries(model.agents.map(agent => [agent.id, agent.label])), [model.agents]);
  const countedEdges = highlight ? model.edges.filter(edge => highlight.edges.has(edge.id) && edge.status !== "ghost") : [];

  return (
    <div className="flow-map" ref={wrapRef} data-hl={highlight ? "" : undefined}>
      <svg
        ref={svgRef}
        className={cx("flow-svg", highlight && "has-hl")}
        viewBox={`0 0 ${layout.width} ${layout.height}`}
        width={layout.width}
        height={layout.height}
        style={{ "--flow-scale": layout.scale } as CSSProperties}
        role="group"
        aria-label="What flows from each source to each agent"
      >
        {layout.offCurve && <path className={cx("flow-ln", "is-ghost", highlight?.off && "hl")} d={layout.offCurve.d} data-source="base" data-group="off" />}
        {model.edges.map(edge => edge.glow && <path key={`glow:${edge.id}`} className="flow-glow" d={layout.curves[edge.id]!.d} />)}
        {model.edges.map((edge, index) => (
          <path
            key={edge.id}
            className={edgeClass(edge)}
            d={layout.curves[edge.id]!.d}
            data-source={edge.source}
            data-agent={edge.agent}
            pathLength={intro && edge.status === "ok" ? 1 : undefined}
            style={{ strokeWidth: lineWeight(edge.total), "--i": Math.min(index, 30) } as CSSProperties}
          />
        ))}
        {model.edges
          .filter(edge => edge.status !== "ghost")
          .map(edge => (
            <path key={`hit:${edge.id}`} className="flow-hit" d={layout.curves[edge.id]!.d} aria-hidden="true" {...bind({ type: "edge", id: edge.id })}>
              <title>{`${sourceLabels[edge.source]} → ${agentLabels[edge.agent]} · ${edge.total} ${edge.total === 1 ? "item" : "items"}`}</title>
            </path>
          ))}

        {model.sources.map(source => {
          const y = layout.sourceY[source.id]!;
          const ref: FlowRef = { type: "source", id: source.id };
          return (
            <g
              key={source.id}
              className={cx("flow-src", `is-${source.kind}`, source.state === "fix" && "is-fix", highlight?.sources.has(source.id) && "hl", sameRef(current, ref) && "sel")}
              aria-label={sourceDescription(source)}
              {...bindNode(ref)}
            >
              <rect className="flow-node-hit" x={0} y={y - layout.hitHeight / 2} width={layout.sourceDot + 14 * layout.scale} height={layout.hitHeight} />
              <circle className="flow-ring" cx={layout.sourceDot} cy={y} r={3.5 * layout.scale} />
              <text className="flow-name" x={layout.labelEnd} y={y} textAnchor="end">
                {truncate(source.label, 20)}
              </text>
              <text className="flow-sub" x={layout.labelEnd} y={y + layout.subDy} textAnchor="end">
                {source.state === "fix" ? "held" : source.subtitle ?? (source.total > 0 ? `${source.total} ${source.total === 1 ? "item" : "items"}` : "nothing yet")}
              </text>
            </g>
          );
        })}

        {model.agents.map(agent => (
          <AgentNode
            key={agent.id}
            agent={agent}
            y={layout.agentY[agent.id]!}
            layout={layout}
            live={live === agent.id}
            liveFiles={liveFiles}
            highlighted={!!highlight?.agents.has(agent.id)}
            selected={sameRef(current, { type: "agent", id: agent.id })}
            props={bindNode({ type: "agent", id: agent.id })}
          />
        ))}

        {model.offGroup && layout.offY !== null && (() => {
          const agents = model.offGroup.agents;
          const ref: FlowRef = { type: "off", id: "off" };
          const y = layout.offY;
          return (
            <g className={cx("flow-agent", "flow-off-group", "is-off", "is-dim", highlight?.off && "hl", sameRef(current, ref) && "sel")}
              aria-label={`${agents.length} ${agents.length === 1 ? "agent" : "agents"} off: ${agents.map(agent => agent.label).join(", ")}`}
              {...bindNode(ref)}>
              <rect className="flow-node-hit" x={layout.agentX} y={y - layout.hitHeight / 2} width={layout.agentWidth} height={layout.hitHeight} />
              <circle className="flow-ring" cx={layout.agentIcon + layout.iconSize / 2} cy={y} r={7 * layout.scale} />
              <text className="flow-name" x={layout.agentText} y={y}>{agents.length} off</text>
              {agents.map((agent, index) => (
                <AgentGlyph key={agent.id} harness={agent.id} x={layout.agentText + index * 15 * layout.scale} y={y + 5 * layout.scale} size={12 * layout.scale} />
              ))}
            </g>
          );
        })()}

        {countedEdges.map(edge => (
          <text key={`cnt:${edge.id}`} className="flow-cnt" x={layout.curves[edge.id]!.mx} y={layout.curves[edge.id]!.my + 3.5} textAnchor="middle">
            {edge.total}
          </text>
        ))}
      </svg>
    </div>
  );
}

function AgentNode({
  agent,
  y,
  layout,
  live,
  liveFiles,
  highlighted,
  selected,
  props,
}: {
  agent: FlowAgent;
  y: number;
  layout: FlowLayout;
  live: boolean;
  liveFiles: number;
  highlighted: boolean;
  selected: boolean;
  props: object;
}) {
  const state = agent.status === "active" ? (agent.state ?? "off") : agent.status;
  const sub = live ? `writing ${liveFiles} ${liveFiles === 1 ? "file" : "files"}` : agent.sub;
  const { agentIcon: icon, iconSize: size } = layout;
  return (
    <g
      className={cx("flow-agent", `is-${state}`, agent.status !== "active" && "is-dim", live && "is-live", highlighted && "hl", selected && "sel")}
      aria-label={`${agent.label}, ${agent.status === "active" ? agent.pillText : agent.sub}`}
      {...props}
    >
      <rect className="flow-node-hit" x={layout.agentX} y={y - layout.hitHeight / 2} width={layout.agentWidth} height={layout.hitHeight} />
      <AgentGlyph harness={agent.id} x={icon} y={y - size / 2} size={size} />
      {/* The state is a badge on the icon's bottom-right corner: a hollow ring, the filled square for a decision. */}
      {agent.decision ? (
        <rect className="flow-square" x={icon + size - BADGE_SIZE / 2 - 1} y={y + size / 2 - BADGE_SIZE / 2 - 1} width={BADGE_SIZE} height={BADGE_SIZE} />
      ) : (
        <circle className="flow-ring" cx={icon + size - 1} cy={y + size / 2 - 1} r={BADGE_SIZE / 2 - 0.5} />
      )}
      <text className="flow-name" x={layout.agentText} y={y}>
        {agent.label}
      </text>
      <text className="flow-sub" x={layout.agentText} y={y + layout.subDy}>
        {sub}
      </text>
    </g>
  );
}
