import { invoke } from "@tauri-apps/api/core";
import { useCallback } from "react";
import { formatReceipt } from "../lib/installPlan";
import type { CodexConfigDefaultsPreview, SetupResult } from "../types";
import type { RunWorkspaceTask } from "./useInstallScreen";
import { useReviewFlowBase } from "./useReviewFlow";

/**
 * "Use Riggverk defaults" for the Codex config as a sub-state of the Codex page:
 * `idle -> loading -> preview -> applying -> idle`.
 *
 * `preview_codex_config_defaults` writes nothing; it returns the differing keys with Riggverk's values, a key-only
 * diff, the plan fingerprint and a one-time token of the config as it is now. `apply` hands exactly those to
 * `apply_codex_config_defaults`, and a stale or expired pair is rejected by the backend and shown here as an error
 * from which the review can be opened again. There is no UI in this hook.
 */

export type CodexDefaultsState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "preview"; preview: CodexConfigDefaultsPreview }
  | { status: "applying"; preview: CodexConfigDefaultsPreview }
  | { status: "error"; what: "preview" | "apply"; message: string };

const IDLE: CodexDefaultsState = { status: "idle" };

export interface UseCodexDefaultsFlowOptions {
  /** The workspace task runner: action lock, run panel, minimum running time. */
  runWorkspaceTask: RunWorkspaceTask;
  /** Reload what the reset may have changed on disk. */
  refresh: () => void | Promise<void>;
  /** A reset that wrote the config finished successfully (rollback candidate). */
  onApplied: (result: SetupResult) => void;
}

export interface CodexDefaultsFlow {
  state: CodexDefaultsState;
  /** The review (or its loading or error state) is showing. */
  open: boolean;
  /** Computes the preview. Asking again while one is loading replaces it; a running apply is not interrupted. */
  openPreview: () => Promise<void>;
  /** `loading | preview | error -> idle`. A running apply cannot be cancelled. */
  close: () => void;
  /** Applies the reviewed reset through the workspace task runner. */
  apply: () => void;
  /** `error -> loading`: the same review again, after a stale or expired preview. */
  retry: () => Promise<void>;
}

/** "approvals_reviewer, sandbox_mode": the keys a reset sets, for the output and the review. */
export function defaultsKeyList(preview: CodexConfigDefaultsPreview): string {
  return preview.keys.map(item => item.key).join(", ");
}

/** Output-pane text for a finished reset: the line the first word tones, then the transaction. */
export function formatCodexDefaultsOutput(preview: CodexConfigDefaultsPreview, result: SetupResult) {
  return formatReceipt({
    fingerprint: preview.plan_fingerprint,
    subject: `use Riggverk defaults ${defaultsKeyList(preview)}`,
    lines: (word, pad) => [
      `${pad(word)}Codex config${result.success ? " · yours backed up" : ""}`,
      ...preview.keys.map(item => `${pad("set")}${item.key} = ${item.riggverk}`),
    ],
    result,
  });
}

export function useCodexDefaultsFlow({ runWorkspaceTask, refresh, onApplied }: UseCodexDefaultsFlowOptions): CodexDefaultsFlow {
  const { state, stateRef, runLoad, close, runApply } = useReviewFlowBase<CodexDefaultsState>({
    idle: IDLE,
    runWorkspaceTask,
    refresh,
    onApplied,
  });

  const openPreview = useCallback(
    () =>
      runLoad({
        loadingState: { status: "loading" },
        load: () => invoke<CodexConfigDefaultsPreview>("preview_codex_config_defaults"),
        onSuccess: preview => ({ status: "preview", preview }),
        onError: message => ({ status: "error", what: "preview", message }),
      }),
    [runLoad],
  );

  const apply = useCallback(() => {
    const current = stateRef.current;
    if (current.status !== "preview") return;
    const { preview } = current;
    if (!preview.plan_fingerprint || !preview.preview_token) return;
    const { plan_fingerprint: planFingerprint, preview_token: previewToken } = preview;
    runApply({
      label: "use Riggverk defaults",
      action: "apply_codex_config_defaults",
      applyingState: { status: "applying", preview },
      restoreState: { status: "preview", preview },
      errorState: message => ({ status: "error", what: "apply", message }),
      invokeApply: () => invoke<SetupResult>("apply_codex_config_defaults", { planFingerprint, previewToken }),
      formatOutput: result => formatCodexDefaultsOutput(preview, result),
    });
  }, [runApply, stateRef]);

  const retry = useCallback(async () => {
    if (stateRef.current.status !== "error") return;
    await openPreview();
  }, [openPreview, stateRef]);

  return { state, open: state.status !== "idle", openPreview, close, apply, retry };
}
