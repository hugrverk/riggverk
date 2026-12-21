import { useCallback, useLayoutEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { HARNESS_NAV_ORDER } from "../lib/harnessInstallation";
import type { EffectiveSkillLoads, InstallAgent } from "../types";

export interface EffectiveSkillLoadsState {
  /** The last successful read; kept while the next one runs, dropped when it fails or there is nothing to read. */
  loads: EffectiveSkillLoads | null;
  loading: boolean;
  /** Last failure. It stays here, like the installation overview's: it never reaches the global error line. */
  error: string | null;
  /** Reads again; resolves when the read has settled. */
  refresh: () => Promise<void>;
}

export interface UseEffectiveSkillLoadsOptions {
  dataFolderOk: boolean;
  /** A workspace task (apply, uninstall, rollback) is running; the view is read again when it ends. */
  busy: boolean;
  enabledHarnessIds: readonly InstallAgent[];
  /** Reuse the CLI probe. A missing version cannot prove which duplicate OpenCode reads. */
  opencodeMajor?: number | null;
  /** Only an OpenCode-only selection waits for the initial runtime check. */
  opencodeReady?: boolean;
  /** Bump to force a read (shared with the installation overview). */
  refreshKey?: number;
}

/**
 * Which skill copies each enabled harness loads (`get_effective_skill_loads`). Read when the workspace is valid,
 * after a running task ends and when the set of enabled harnesses changes, next to the installation overview:
 * both describe the same folders. Read-only on the backend.
 */
export function useEffectiveSkillLoads({
  dataFolderOk,
  busy,
  enabledHarnessIds,
  opencodeMajor,
  opencodeReady = true,
  refreshKey,
}: UseEffectiveSkillLoadsOptions): EffectiveSkillLoadsState {
  const [loads, setLoads] = useState<EffectiveSkillLoads | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const generationRef = useRef(0);
  // A string key keeps `refresh` stable while the set is unchanged (the array identity changes every render).
  const harnessKey = HARNESS_NAV_ORDER.filter((harness) => enabledHarnessIds.includes(harness)).join(",");
  const opencodeEnabled = enabledHarnessIds.includes("opencode");
  // Other harnesses can report immediately. A later CLI version refines OpenCode's folder order.
  const waitingForOpenCode = dataFolderOk && harnessKey === "opencode" && !opencodeReady;
  const major = opencodeEnabled ? opencodeMajor ?? null : null;

  const refresh = useCallback(async () => {
    const generation = ++generationRef.current;
    if (!dataFolderOk || harnessKey === "") {
      setLoads(null);
      setError(null);
      setLoading(false);
      return;
    }
    setLoading(true);
    try {
      const next = await invoke<EffectiveSkillLoads>("get_effective_skill_loads", { opencodeMajor: major });
      if (generation !== generationRef.current) return;
      setLoads(next);
      setError(null);
    } catch (failure) {
      if (generation !== generationRef.current) return;
      setLoads(null);
      setError(failure instanceof Error ? failure.message : String(failure));
    }
    setLoading(false);
  }, [dataFolderOk, harnessKey, major]);

  // Invalidate the previous scan before paint on a scope change or write. The
  // previous data can still back the map, but must not be presented as current.
  useLayoutEffect(() => {
    if (!busy && !waitingForOpenCode) void refresh();
    return () => { generationRef.current += 1; };
  }, [busy, waitingForOpenCode, refresh, refreshKey]);

  return useMemo(
    () => ({ loads, loading: busy || waitingForOpenCode || loading, error, refresh }),
    [loads, loading, busy, waitingForOpenCode, error, refresh],
  );
}
