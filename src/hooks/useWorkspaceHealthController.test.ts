import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { WorkspaceDiagnostics } from "../types";
import { useWorkspaceHealthController } from "./useWorkspaceHealthController";

const invoke = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invoke(...args),
}));

const diagnosticsA = { id: "diagnostics-a" } as unknown as WorkspaceDiagnostics;
const diagnosticsB = { id: "diagnostics-b" } as unknown as WorkspaceDiagnostics;

function createDeps(workspaceGeneration = 0) {
  const workspaceLoadGenerationRef = { current: workspaceGeneration };
  return {
    deps: {
      setError: vi.fn(),
      workspaceLoadGenerationRef,
      isWorkspaceLoadCurrent: (generation: number) => generation === workspaceLoadGenerationRef.current,
    },
    workspaceLoadGenerationRef,
  };
}

function deferred<T>() {
  let resolve: (value: T) => void = () => {};
  let reject: (reason?: unknown) => void = () => {};
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

describe("useWorkspaceHealthController workspace diagnostics", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("keeps the newest health per harness and discards results for a disabled harness", async () => {
    const { deps } = createDeps();
    const { result } = renderHook(() => useWorkspaceHealthController(deps));
    const old = deferred<unknown>();
    const disabled = deferred<unknown>();
    invoke.mockReturnValueOnce(old.promise).mockReturnValueOnce(disabled.promise)
      .mockResolvedValueOnce({ status: "new" }).mockResolvedValueOnce({ status: "other" });

    const first = result.current.loadCodexRuntimeHealth();
    const second = result.current.loadLightRuntimeHealth("antigravity");
    await act(async () => {
      await result.current.loadCodexRuntimeHealth();
      await result.current.loadLightRuntimeHealth("pi");
      result.current.clearHarnessHealth("antigravity");
    });
    await act(async () => {
      old.reject("late");
      disabled.resolve({ status: "old" });
      await Promise.all([first, second]);
    });
    expect(result.current.codexRuntimeHealth).toEqual({ status: "new" });
    expect(result.current.lightRuntimeHealth.antigravity).toBeNull();
    expect(result.current.lightRuntimeHealth.pi).toEqual({ status: "other" });
  });

  it("clears stale diagnostics on failure and restores them on recovery", async () => {
    const { deps } = createDeps();
    const { result } = renderHook(() => useWorkspaceHealthController(deps));

    invoke.mockResolvedValueOnce(diagnosticsA);
    await act(async () => {
      await result.current.loadWorkspaceDiagnostics();
    });

    expect(invoke).toHaveBeenCalledWith("get_workspace_diagnostics");
    expect(result.current.workspaceDiagnostics).toBe(diagnosticsA);
    expect(result.current.workspaceDiagnosticsFailed).toBe(false);
    expect(deps.setError).not.toHaveBeenCalled();

    invoke.mockRejectedValueOnce("disk read failed");
    await act(async () => {
      await result.current.loadWorkspaceDiagnostics();
    });

    expect(result.current.workspaceDiagnostics).toBeNull();
    expect(result.current.workspaceDiagnosticsFailed).toBe(true);
    expect(deps.setError).toHaveBeenCalledWith("Workspace diagnostics: disk read failed");

    invoke.mockResolvedValueOnce(diagnosticsB);
    await act(async () => {
      await result.current.loadWorkspaceDiagnostics();
    });

    expect(result.current.workspaceDiagnostics).toBe(diagnosticsB);
    expect(result.current.workspaceDiagnosticsFailed).toBe(false);
    expect(deps.setError).toHaveBeenCalledTimes(1);
  });

  it("ignores an older request resolving after a newer failure in the same generation", async () => {
    const { deps } = createDeps();
    const { result } = renderHook(() => useWorkspaceHealthController(deps));
    const first = deferred<WorkspaceDiagnostics>();
    const second = deferred<WorkspaceDiagnostics>();

    invoke.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    let firstHandle: Promise<void>;
    let secondHandle: Promise<void>;
    await act(async () => {
      firstHandle = result.current.loadWorkspaceDiagnostics();
      secondHandle = result.current.loadWorkspaceDiagnostics();
    });

    await act(async () => {
      second.reject("later failure");
      await secondHandle!;
    });

    expect(result.current.workspaceDiagnostics).toBeNull();
    expect(result.current.workspaceDiagnosticsFailed).toBe(true);
    expect(deps.setError).toHaveBeenCalledWith("Workspace diagnostics: later failure");

    await act(async () => {
      first.resolve(diagnosticsA);
      await firstHandle!;
    });

    expect(result.current.workspaceDiagnostics).toBeNull();
    expect(result.current.workspaceDiagnosticsFailed).toBe(true);
    expect(deps.setError).toHaveBeenCalledTimes(1);
  });

  it("ignores an older request rejecting after a newer success in the same generation", async () => {
    const { deps } = createDeps();
    const { result } = renderHook(() => useWorkspaceHealthController(deps));
    const first = deferred<WorkspaceDiagnostics>();
    const second = deferred<WorkspaceDiagnostics>();

    invoke.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);

    let firstHandle: Promise<void>;
    let secondHandle: Promise<void>;
    await act(async () => {
      firstHandle = result.current.loadWorkspaceDiagnostics();
      secondHandle = result.current.loadWorkspaceDiagnostics();
    });

    await act(async () => {
      second.resolve(diagnosticsB);
      await secondHandle!;
    });

    expect(result.current.workspaceDiagnostics).toBe(diagnosticsB);
    expect(result.current.workspaceDiagnosticsFailed).toBe(false);

    await act(async () => {
      first.reject("stale failure");
      await firstHandle!;
    });

    expect(result.current.workspaceDiagnostics).toBe(diagnosticsB);
    expect(result.current.workspaceDiagnosticsFailed).toBe(false);
    expect(deps.setError).not.toHaveBeenCalled();
  });

  it("does not let an obsolete caller invalidate the current refresh", async () => {
    const { deps } = createDeps(2);
    const { result } = renderHook(() => useWorkspaceHealthController(deps));
    const valid = deferred<WorkspaceDiagnostics>();
    invoke.mockReturnValueOnce(valid.promise).mockResolvedValueOnce(diagnosticsB);
    await act(async () => {
      const current = result.current.loadWorkspaceDiagnostics(2);
      await result.current.loadWorkspaceDiagnostics(1);
      valid.resolve(diagnosticsA);
      await current;
    });
    expect(result.current.workspaceDiagnostics).toBe(diagnosticsA);
  });

  it("ignores a resolving request from an obsolete workspace generation", async () => {
    const { deps, workspaceLoadGenerationRef } = createDeps(0);
    const { result } = renderHook(() => useWorkspaceHealthController(deps));
    const pending = deferred<WorkspaceDiagnostics>();

    invoke.mockReturnValueOnce(pending.promise);

    let handle: Promise<void>;
    await act(async () => {
      handle = result.current.loadWorkspaceDiagnostics();
      workspaceLoadGenerationRef.current = 1;
    });

    await act(async () => {
      pending.resolve(diagnosticsA);
      await handle!;
    });

    expect(result.current.workspaceDiagnostics).toBeNull();
    expect(result.current.workspaceDiagnosticsFailed).toBe(false);
    expect(deps.setError).not.toHaveBeenCalled();
  });

  it("ignores a rejecting request from an obsolete workspace generation", async () => {
    const { deps, workspaceLoadGenerationRef } = createDeps(0);
    const { result } = renderHook(() => useWorkspaceHealthController(deps));

    invoke.mockResolvedValueOnce(diagnosticsA);
    await act(async () => {
      await result.current.loadWorkspaceDiagnostics();
    });

    const pending = deferred<WorkspaceDiagnostics>();
    invoke.mockReturnValueOnce(pending.promise);

    let handle: Promise<void>;
    await act(async () => {
      handle = result.current.loadWorkspaceDiagnostics();
      workspaceLoadGenerationRef.current = 1;
    });

    await act(async () => {
      pending.reject("obsolete failure");
      await handle!;
    });

    expect(result.current.workspaceDiagnostics).toBe(diagnosticsA);
    expect(result.current.workspaceDiagnosticsFailed).toBe(false);
    expect(deps.setError).not.toHaveBeenCalled();
  });
});
