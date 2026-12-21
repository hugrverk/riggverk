import { invoke } from "@tauri-apps/api/core";
import { useCallback } from "react";
import type { FileDiffView, FilesSurfaceId, SetupResult, TakeBundledPreview, TakeBundledUnit } from "../types";
import type { RunWorkspaceTask } from "./useInstallScreen";
import { formatReceipt } from "../lib/installPlan";
import { plural } from "../lib/plural";
import { useReviewFlowBase } from "./useReviewFlow";

/**
 * The conflict review as a sub-state of a harness page:
 * `idle -> loading -> diff | bundled -> applying -> idle`.
 *
 * The diff is read-only: `preview_file_diff` compares the installed files of one skill or agent with the bundled
 * ones and writes nothing. A take-bundled preview carries the plan fingerprint and the one-time token of the files
 * as they are now; `apply` hands exactly those to `apply_take_bundled`, and a stale or expired pair is rejected by
 * the backend and shown here as an error from which the review can be opened again. There is no UI in this hook.
 */

export type FileReviewState =
  | { status: "idle" }
  | { status: "loading"; surface: FilesSurfaceId; unit: string; what: "diff" | "bundled" }
  | { status: "diff"; surface: FilesSurfaceId; unit: string; diff: FileDiffView }
  | { status: "bundled"; surface: FilesSurfaceId; unit: string; preview: TakeBundledPreview }
  | { status: "applying"; surface: FilesSurfaceId; unit: string; preview: TakeBundledPreview }
  | { status: "error"; surface: FilesSurfaceId; unit: string; what: "diff" | "bundled" | "apply"; message: string };

const IDLE: FileReviewState = { status: "idle" };

/**
 * The diff is read inline on the page (the Compare fold-out under the files cell): while it loads, while it shows and
 * when its preview failed. The take-bundled preview and its apply are a review that takes the page's place.
 */
export function isInlineFileState(state: FileReviewState): boolean {
  return state.status === "diff" || ((state.status === "loading" || state.status === "error") && state.what === "diff");
}

export interface UseFileConflictFlowOptions {
  /** The workspace task runner: action lock, run panel, minimum running time. */
  runWorkspaceTask: RunWorkspaceTask;
  /** Reload what a take bundled may have changed on disk. */
  refresh: () => void | Promise<void>;
  /** A take bundled that wrote files finished successfully (rollback candidate). */
  onApplied: (result: SetupResult) => void;
}

export interface FileConflictFlow {
  state: FileReviewState;
  /** A review (or its loading or error state) is showing, inline or in place of the page. */
  open: boolean;
  /** A diff is showing inline under the files cell: the page stays, its keys keep working. */
  inline: boolean;
  /** A review has taken the page's place (take bundled and its apply): `open` without the inline diff. */
  reviewing: boolean;
  /** Computes the diff of one unit. Asking again while one is loading replaces it; a running apply is not interrupted. */
  openDiff: (surface: FilesSurfaceId, unit: string) => Promise<void>;
  /** Computes the take-bundled preview of one unit, the same way. */
  openBundled: (surface: FilesSurfaceId, unit: string) => Promise<void>;
  /** `loading | diff | bundled | error -> idle`. A running apply cannot be cancelled. */
  close: () => void;
  /** Applies the reviewed take bundled through the workspace task runner. */
  apply: () => void;
  /** `error -> loading`: the same review again, after a stale or expired preview. */
  retry: () => Promise<void>;
}

/** "tdd", "tdd (2 files)": what a take bundled replaces, for the output and the review. */
export function takeBundledTitle(unit: TakeBundledUnit): string {
  const files = unit.files.length + unit.more_files;
  return files > 1 ? `${unit.name} (${plural(files, "file")})` : unit.name;
}

/** Output-pane text for a finished take bundled: the line the first word tones, then the transaction. */
export function formatTakeBundledOutput(preview: TakeBundledPreview, result: SetupResult) {
  const names = preview.units.map(unit => takeBundledTitle(unit)).join(", ");
  return formatReceipt({
    fingerprint: preview.plan_fingerprint,
    subject: `take bundled ${names}`,
    lines: (word, pad) => [`${pad(word)}${names}${result.success ? " · yours backed up" : ""}`],
    result,
  });
}

export function useFileConflictFlow({ runWorkspaceTask, refresh, onApplied }: UseFileConflictFlowOptions): FileConflictFlow {
  const { state, stateRef, runLoad, close, runApply } = useReviewFlowBase<FileReviewState>({
    idle: IDLE,
    runWorkspaceTask,
    refresh,
    onApplied,
  });

  const openDiff = useCallback(
    (surface: FilesSurfaceId, unit: string) =>
      runLoad({
        loadingState: { status: "loading", surface, unit, what: "diff" },
        load: () => invoke<FileDiffView>("preview_file_diff", { surface, unit }),
        onSuccess: diff => ({ status: "diff", surface, unit, diff }),
        onError: message => ({ status: "error", surface, unit, what: "diff", message }),
      }),
    [runLoad],
  );

  const openBundled = useCallback(
    (surface: FilesSurfaceId, unit: string) =>
      runLoad({
        loadingState: { status: "loading", surface, unit, what: "bundled" },
        load: () => invoke<TakeBundledPreview>("preview_take_bundled", { surface, units: [unit] }),
        onSuccess: preview => ({ status: "bundled", surface, unit, preview }),
        onError: message => ({ status: "error", surface, unit, what: "bundled", message }),
      }),
    [runLoad],
  );

  const apply = useCallback(() => {
    const current = stateRef.current;
    if (current.status !== "bundled") return;
    const { surface, unit, preview } = current;
    if (!preview.plan_fingerprint || !preview.preview_token) return;
    const { plan_fingerprint: planFingerprint, preview_token: previewToken } = preview;
    const title = preview.units.map(candidate => candidate.name).join(", ");
    runApply({
      label: `take bundled ${title}`,
      action: "apply_take_bundled",
      actionLabel: `apply_take_bundled ${title}`,
      applyingState: { status: "applying", surface, unit, preview },
      restoreState: { status: "bundled", surface, unit, preview },
      errorState: message => ({ status: "error", surface, unit, what: "apply", message }),
      invokeApply: () => invoke<SetupResult>("apply_take_bundled", { surface, units: [unit], planFingerprint, previewToken }),
      formatOutput: result => formatTakeBundledOutput(preview, result),
    });
  }, [runApply, stateRef]);

  const retry = useCallback(async () => {
    const current = stateRef.current;
    if (current.status !== "error") return;
    if (current.what === "diff") await openDiff(current.surface, current.unit);
    else await openBundled(current.surface, current.unit);
  }, [openDiff, openBundled, stateRef]);

  const open = state.status !== "idle";
  const inline = isInlineFileState(state);
  return { state, open, inline, reviewing: open && !inline, openDiff, openBundled, close, apply, retry };
}
