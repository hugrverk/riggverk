import { HARNESS_LABELS } from "../../lib/harnessInstallation";
import type { InstallAgent } from "../../types";
import { TButton } from "../../ui/TButton";

export interface MoreAgentsRowProps {
  /** The agents that are off, in sidebar order. */
  disabled: readonly InstallAgent[];
  /** Turning an agent on is a Settings switch. */
  onAdd: () => void;
}

export function MoreAgentsRow({ disabled, onAdd }: MoreAgentsRowProps) {
  if (disabled.length === 0) return null;
  const names = disabled.map(harness => HARNESS_LABELS[harness]);
  return (
    <section className="ov-cell ov-span3 ov-more" aria-label="Agents that are off">
      <span>{disabled.length} off</span>
      <span className="ov-chips">
        {names.map(name => (
          <span key={name}>{name}</span>
        ))}
      </span>
      <TButton keys={[]} onClick={onAdd}>
        Add agents…
      </TButton>
    </section>
  );
}
