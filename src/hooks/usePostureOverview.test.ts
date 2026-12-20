import { renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { CLEAN_CODEX, RISKY_CLAUDE } from "../test/pageFixtures";
import type { InstallAgent } from "../types";
import { usePostureOverview } from "./usePostureOverview";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string, args: { harness?: InstallAgent; harnesses?: InstallAgent[] }) => {
    if (command === "get_security_posture_overview") {
      return (args.harnesses ?? []).flatMap(harness => {
        if (harness === "claude") return [RISKY_CLAUDE];
        if (harness === "codex") return [CLEAN_CODEX];
        return [];
      });
    }
    if (args.harness === "claude") return RISKY_CLAUDE;
    if (args.harness === "codex") return CLEAN_CODEX;
    throw new Error("could not read");
  });
});

describe("usePostureOverview", () => {
  it("batches all enabled agents in one overview call", async () => {
    const { result } = renderHook(() => usePostureOverview(["codex", "claude", "cursor"], 0));
    await waitFor(() => expect(Object.keys(result.current).sort()).toEqual(["claude", "codex"]));
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith("get_security_posture_overview", { harnesses: ["codex", "claude", "cursor"] });
    expect(result.current.claude).toBe(RISKY_CLAUDE);
  });

  it("falls back to per-harness reads when the batch command fails and leaves out failing agents", async () => {
    invokeMock.mockImplementation(async (command: string, args: { harness?: InstallAgent }) => {
      if (command === "get_security_posture_overview") throw new Error("batch unavailable");
      if (args.harness === "claude") return RISKY_CLAUDE;
      if (args.harness === "codex") return CLEAN_CODEX;
      throw new Error("could not read");
    });
    const { result } = renderHook(() => usePostureOverview(["codex", "claude", "cursor"], 0));
    await waitFor(() => expect(Object.keys(result.current).sort()).toEqual(["claude", "codex"]));
    expect(invokeMock).toHaveBeenCalledWith("get_security_posture", { harness: "cursor" });
    expect(result.current.claude).toBe(RISKY_CLAUDE);
  });

  it("ignores an answer that is for another agent or has the wrong shape", async () => {
    invokeMock.mockImplementation(async () => [CLEAN_CODEX]);
    const { result } = renderHook(() => usePostureOverview(["claude"], 0));
    await waitFor(() => expect(invokeMock).toHaveBeenCalled());
    await Promise.resolve();
    expect(result.current).toEqual({});
    invokeMock.mockImplementation(async () => undefined);
    const odd = renderHook(() => usePostureOverview(["codex"], 0));
    await waitFor(() => expect(invokeMock).toHaveBeenCalledWith("get_security_posture", { harness: "codex" }));
    await Promise.resolve();
    expect(odd.result.current).toEqual({});
  });

  it("reads again when the refresh key changes", async () => {
    const { rerender } = renderHook(({ key }) => usePostureOverview(["codex"], key), { initialProps: { key: 1 } });
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(1));
    rerender({ key: 2 });
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(2));
  });

  it("does not read again when the key first moves off 0, as the first check completes after the mount read", async () => {
    const { result, rerender } = renderHook(({ key }) => usePostureOverview(["codex"], key), { initialProps: { key: 0 } });
    await waitFor(() => expect(Object.keys(result.current)).toEqual(["codex"]));
    rerender({ key: 1700000000000 });
    await Promise.resolve();
    expect(invokeMock).toHaveBeenCalledTimes(1);
    rerender({ key: 1700000005000 });
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(2));
  });

  it("still reads a new agent when the key moves off 0 in the same render", async () => {
    const { rerender } = renderHook(({ agents, key }) => usePostureOverview(agents, key), {
      initialProps: { agents: ["codex"] as InstallAgent[], key: 0 },
    });
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(1));
    rerender({ agents: ["codex", "claude"], key: 1700000000000 });
    await waitFor(() => expect(invokeMock).toHaveBeenCalledTimes(2));
  });
});
