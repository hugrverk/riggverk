import { act, renderHook } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ActionResult } from "../components/TerminalOutput";
import { useWorkspaceActions } from "./useWorkspaceActions";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

const okResult: ActionResult = { success: true, action: "demo", stdout: "done", stderr: "", exit_code: 0 };

describe("useWorkspaceActions", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it("keeps the task busy through a workspace reset and drops its old log", async () => {
    const { result } = renderHook(() => useWorkspaceActions({ setError: vi.fn() }));
    let finish!: (value: ActionResult) => void;
    let handle!: Promise<ActionResult | null>;
    act(() => {
      handle = result.current.runWsTask({
        label: "demo", action: "demo", toActionResult: r => r,
        task: () => new Promise<ActionResult>(resolve => { finish = resolve; }),
      });
    });
    act(() => {
      result.current.workspaceActionRequestIdRef.current++;
      result.current.resetTerminalOutput();
    });
    expect(result.current.wsRunning).toBe("demo");
    await act(async () => {
      finish(okResult);
      await vi.advanceTimersByTimeAsync(1000);
      await handle;
    });
    expect(result.current.wsRunning).toBeNull();
    expect(result.current.wsLog).toBeNull();
  });

  it("does not re-render its owner on an animation tick while a task runs", async () => {
    let renders = 0;
    const { result } = renderHook(() => {
      renders += 1;
      return useWorkspaceActions({ setError: () => {} });
    });

    let release: (value: ActionResult) => void = () => {};
    let taskHandle: Promise<ActionResult | null>;
    await act(async () => {
      taskHandle = result.current.runWsTask({
        label: "demo",
        action: "demo",
        task: () => new Promise<ActionResult>(resolve => {
          release = resolve;
        }),
        toActionResult: r => r,
      });
    });
    expect(result.current.wsRunning).toBe("demo");

    const rendersWhileRunning = renders;
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2000);
    });
    expect(renders).toBe(rendersWhileRunning);

    await act(async () => {
      release(okResult);
      await vi.advanceTimersByTimeAsync(1000);
      await taskHandle;
    });
    expect(result.current.wsRunning).toBeNull();
    expect(result.current.wsLog).toEqual(okResult);
  });

  it("returns the task result when only the refresh after it throws", async () => {
    const setError = vi.fn();
    const { result } = renderHook(() => useWorkspaceActions({ setError }));
    let returned: ActionResult | null = null;
    await act(async () => {
      const handle = result.current.runWsTask({
        label: "demo",
        action: "demo",
        task: async () => okResult,
        toActionResult: r => r,
        refresh: async () => {
          throw new Error("refresh broke");
        },
      });
      await vi.advanceTimersByTimeAsync(1000);
      returned = await handle;
    });
    // The write succeeded: the log stays a success and the caller does not treat the run as "nothing ran".
    expect(returned).toEqual(okResult);
    expect(result.current.wsLog).toEqual(okResult);
    expect(setError).toHaveBeenLastCalledWith(expect.stringContaining("refresh broke"));
  });
});
