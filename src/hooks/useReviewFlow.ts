import { useCallback, useEffect, useRef, useState } from "react";
import { errorMessage } from "../lib/workspaceErrors";
import type { ActionResult, SetupResult } from "../types";
import type { RunWorkspaceTask } from "./useInstallScreen";

type ApplyOutcome = { result: SetupResult; message?: undefined } | { result: null; message: string };

export interface ReviewApplySpec<S> {
  label: string;
  action: string;
  applyingState: S;
  restoreState: S;
  errorState: (message: string) => S;
  invokeApply: () => Promise<SetupResult>;
  formatOutput: (result: SetupResult) => Pick<ActionResult, "stdout" | "stderr">;
  actionLabel?: string;
}

/**
 * Shared state-machine plumbing for page-level review flows (`useRulesFlow`, `useFileConflictFlow`,
 * `useCodexDefaultsFlow`): synchronous `stateRef` gating, request-generation cancellation, unmount
 * guard, `close`, and `runWorkspaceTask`-backed `apply`.
 */
export function useReviewFlowBase<S extends { status: string }>({
  idle,
  blockLoadWhileLoading = false,
  runWorkspaceTask,
  refresh,
  onApplied,
}: {
  idle: S;
  blockLoadWhileLoading?: boolean;
  runWorkspaceTask: RunWorkspaceTask;
  refresh: () => void | Promise<void>;
  onApplied: (result: SetupResult) => void;
}) {
  const [state, setState] = useState<S>(idle);
  // The ref is the source of truth for gating: two keypresses can land before React re-renders.
  const stateRef = useRef<S>(idle);
  const requestRef = useRef(0);
  const applyingRef = useRef(false);

  const commit = useCallback((next: S) => {
    stateRef.current = next;
    setState(next);
  }, []);

  useEffect(
    () => () => {
      // A preview that resolves after unmount must not update state.
      requestRef.current += 1;
    },
    [],
  );

  const runLoad = useCallback(
    async <T,>({
      loadingState,
      load,
      onSuccess,
      onError,
      beforeLoad,
    }: {
      loadingState: S;
      load: () => Promise<T>;
      onSuccess: (value: T) => S;
      onError: (message: string) => S;
      beforeLoad?: () => void;
    }) => {
      const status = stateRef.current.status;
      if (status === "applying" || (blockLoadWhileLoading && status === "loading")) return;
      const id = ++requestRef.current;
      beforeLoad?.();
      commit(loadingState);
      try {
        const value = await load();
        if (id === requestRef.current) commit(onSuccess(value));
      } catch (e) {
        if (id === requestRef.current) commit(onError(errorMessage(e)));
      }
    },
    [blockLoadWhileLoading, commit],
  );

  const close = useCallback(() => {
    const status = stateRef.current.status;
    if (status === "idle" || status === "applying") return;
    requestRef.current += 1;
    commit(idle);
  }, [commit, idle]);

  const runApply = useCallback(
    (spec: ReviewApplySpec<S>) => {
      if (applyingRef.current) return;
      applyingRef.current = true;
      commit(spec.applyingState);
      const actionText = spec.actionLabel ?? spec.action;
      void runWorkspaceTask<ApplyOutcome>({
        label: spec.label,
        action: spec.action,
        task: async (): Promise<ApplyOutcome> => {
          try {
            return { result: await spec.invokeApply() };
          } catch (e) {
            return { result: null, message: errorMessage(e) };
          }
        },
        toActionResult: (outcome): ActionResult => {
          // The backend rejects a stale fingerprint or an expired token before anything runs; the review keeps the message.
          if (!outcome.result) return { success: false, action: actionText, stdout: "", stderr: outcome.message, exit_code: null };
          return {
            success: outcome.result.success,
            action: actionText,
            ...spec.formatOutput(outcome.result),
            exit_code: outcome.result.success ? 0 : 1,
          };
        },
        refresh,
      })
        .then(outcome => {
          if (!outcome) {
            // The task runner was busy or superseded: nothing ran, the review stays as it was.
            commit(spec.restoreState);
          } else if (!outcome.result) {
            commit(spec.errorState(outcome.message));
          } else {
            commit(idle);
            if (outcome.result.success) onApplied(outcome.result);
          }
        })
        .finally(() => {
          applyingRef.current = false;
        });
    },
    [commit, idle, runWorkspaceTask, refresh, onApplied],
  );

  return { state, stateRef, runLoad, close, runApply };
}
