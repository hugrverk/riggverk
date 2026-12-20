import { createContext, useContext, type ReactNode } from "react";
import { useApplyProgress } from "../../hooks/useApplyProgress";
import type { ApplyProgress } from "../../types";

const ApplyProgressContext = createContext<ApplyProgress | null>(null);

/**
 * Isolates apply-progress subscription from `AppShell` so backend progress ticks only re-render
 * components that display progress (`RunPanel`, `OverviewView`, `HarnessPage`).
 */
export function ApplyProgressProvider({ running, children }: { running: string | null; children: ReactNode }) {
  const progress = useApplyProgress(running);
  return <ApplyProgressContext.Provider value={progress}>{children}</ApplyProgressContext.Provider>;
}

/**
 * Returns an explicit `override` prop when passed (preserving direct unit tests), otherwise reads
 * the live progress from `ApplyProgressProvider`.
 */
export function useCurrentApplyProgress(override?: ApplyProgress | null): ApplyProgress | null {
  const fromContext = useContext(ApplyProgressContext);
  return override !== undefined ? override : fromContext;
}
