import { invoke } from "@tauri-apps/api/core";
import { useCallback, useRef, useState, type MutableRefObject } from "react";
import { isLightAgent } from "../lib/harnessInstallation";
import { errorMessage, isInvalidWorkspaceError } from "../lib/workspaceErrors";
import type {
  ClaudeRuntimeHealth,
  CodexRuntimeHealth,
  CursorProfileHealth,
  LightAgent,
  LightRuntimeHealth,
  OpenCodeRuntimeHealth,
  WorkspaceDiagnostics,
  InstallAgent,
} from "../types";

export interface WorkspaceHealthControllerDeps {
  setError: (message: string | null) => void;
  workspaceLoadGenerationRef: MutableRefObject<number>;
  isWorkspaceLoadCurrent: (generation: number) => boolean;
}

export function useWorkspaceHealthController({
  setError,
  workspaceLoadGenerationRef,
  isWorkspaceLoadCurrent,
}: WorkspaceHealthControllerDeps) {
  const [workspaceDiagnostics, setWorkspaceDiagnostics] = useState<WorkspaceDiagnostics | null>(null);
  const [workspaceDiagnosticsFailed, setWorkspaceDiagnosticsFailed] = useState(false);
  const [opencodeRuntimeHealth, setOpencodeRuntimeHealth] = useState<OpenCodeRuntimeHealth | null>(null);
  const [opencodeRuntimeHealthSettled, setOpencodeRuntimeHealthSettled] = useState(false);
  const [codexRuntimeHealth, setCodexRuntimeHealth] = useState<CodexRuntimeHealth | null>(null);
  const [cursorProfileHealth, setCursorProfileHealth] = useState<CursorProfileHealth | null>(null);
  const [claudeRuntimeHealth, setClaudeRuntimeHealth] = useState<ClaudeRuntimeHealth | null>(null);
  // Copilot, Pi, Kilo and Antigravity share one command and one page; a harness that is off has no entry.
  const [lightRuntimeHealth, setLightRuntimeHealth] = useState<Partial<Record<LightAgent, LightRuntimeHealth | null>>>({});
  // A toggle and its autosave can both start probes in the same workspace generation.
  const latest = useRef(new Map<InstallAgent | "diagnostics", symbol>());
  const beginProbe = useCallback((key: InstallAgent | "diagnostics", generation: number) => {
    if (!isWorkspaceLoadCurrent(generation)) return null;
    const id = Symbol();
    latest.current.set(key, id);
    return () => isWorkspaceLoadCurrent(generation) && latest.current.get(key) === id;
  }, [isWorkspaceLoadCurrent]);

  const loadWorkspaceDiagnostics = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const current = beginProbe("diagnostics", generation);
    if (!current) return;
    try {
      const diagnostics = await invoke<WorkspaceDiagnostics>("get_workspace_diagnostics");
      if (!current()) return;
      setWorkspaceDiagnostics(diagnostics);
      setWorkspaceDiagnosticsFailed(false);
    } catch (e) {
      if (!current()) return;
      setWorkspaceDiagnostics(null);
      setWorkspaceDiagnosticsFailed(true);
      setError(`Workspace diagnostics: ${errorMessage(e)}`);
    }
  }, [beginProbe, setError, workspaceLoadGenerationRef]);

  const loadCodexRuntimeHealth = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const current = beginProbe("codex", generation);
    if (!current) return;
    try {
      const health = await invoke<CodexRuntimeHealth>("get_codex_runtime_health");
      if (!current()) return;
      setCodexRuntimeHealth(health);
    } catch {
      if (!current()) return;
      setCodexRuntimeHealth(null);
    }
  }, [beginProbe, workspaceLoadGenerationRef]);

  const loadOpenCodeRuntimeHealth = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const current = beginProbe("opencode", generation);
    if (!current) return;
    try {
      const health = await invoke<OpenCodeRuntimeHealth>("get_opencode_runtime_health");
      if (!current()) return;
      setOpencodeRuntimeHealth(health);
      setOpencodeRuntimeHealthSettled(true);
    } catch {
      if (!current()) return;
      setOpencodeRuntimeHealth(null);
      setOpencodeRuntimeHealthSettled(true);
    }
  }, [beginProbe, workspaceLoadGenerationRef]);

  const loadCursorProfileHealth = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const current = beginProbe("cursor", generation);
    if (!current) return;
    try {
      const health = await invoke<CursorProfileHealth>("get_cursor_profile_health");
      if (!current()) return;
      setCursorProfileHealth(health);
    } catch (e) {
      if (!current()) return;
      setCursorProfileHealth(null);
      if (!isInvalidWorkspaceError(e)) setError(`Grok Build desktop profile: ${errorMessage(e)}`);
    }
  }, [beginProbe, setError, workspaceLoadGenerationRef]);

  const loadClaudeRuntimeHealth = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const current = beginProbe("claude", generation);
    if (!current) return;
    try {
      const health = await invoke<ClaudeRuntimeHealth>("get_claude_runtime_health");
      if (!current()) return;
      setClaudeRuntimeHealth(health);
    } catch {
      if (!current()) return;
      setClaudeRuntimeHealth(null);
    }
  }, [beginProbe, workspaceLoadGenerationRef]);

  const loadLightRuntimeHealth = useCallback(async (harness: LightAgent, generation = workspaceLoadGenerationRef.current) => {
    const current = beginProbe(harness, generation);
    if (!current) return;
    try {
      const health = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness });
      if (!current()) return;
      setLightRuntimeHealth(previous => ({ ...previous, [harness]: health }));
    } catch {
      if (!current()) return;
      setLightRuntimeHealth(previous => ({ ...previous, [harness]: null }));
    }
  }, [beginProbe, workspaceLoadGenerationRef]);

  const resetWorkspaceHealthState = useCallback(() => {
    latest.current.clear();
    setWorkspaceDiagnostics(null);
    setWorkspaceDiagnosticsFailed(false);
    setOpencodeRuntimeHealth(null);
    setOpencodeRuntimeHealthSettled(false);
    setCodexRuntimeHealth(null);
    setCursorProfileHealth(null);
    setClaudeRuntimeHealth(null);
    setLightRuntimeHealth({});
  }, []);

  const clearHarnessHealth = useCallback((harness: InstallAgent) => {
    latest.current.delete(harness);
    if (isLightAgent(harness)) {
      setLightRuntimeHealth(previous => ({ ...previous, [harness]: null }));
      return;
    }
    switch (harness) {
      case "codex": setCodexRuntimeHealth(null); break;
      case "opencode":
        setOpencodeRuntimeHealth(null);
        // The cancelled probe cannot settle later. The saved selection may still include OpenCode.
        setOpencodeRuntimeHealthSettled(true);
        break;
      case "claude": setClaudeRuntimeHealth(null); break;
      case "cursor": setCursorProfileHealth(null); break;
    }
  }, []);

  return {
    workspaceDiagnostics,
    workspaceDiagnosticsFailed,
    opencodeRuntimeHealth,
    opencodeRuntimeHealthSettled,
    codexRuntimeHealth,
    cursorProfileHealth,
    claudeRuntimeHealth,
    lightRuntimeHealth,
    loadWorkspaceDiagnostics,
    loadOpenCodeRuntimeHealth,
    loadCodexRuntimeHealth,
    loadCursorProfileHealth,
    loadClaudeRuntimeHealth,
    loadLightRuntimeHealth,
    resetWorkspaceHealthState,
    clearHarnessHealth,
    isInvalidWorkspaceError,
  };
}
