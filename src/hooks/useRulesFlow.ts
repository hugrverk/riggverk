import { invoke } from "@tauri-apps/api/core";
import { useCallback, useRef } from "react";
import { formatReceipt, surfaceTitle } from "../lib/installPlan";
import type {
  RulesConversionPreview,
  RulesDiffMode,
  RulesDiffView,
  RulesSurfaceId,
  SetupResult,
} from "../types";
import type { RunWorkspaceTask } from "./useInstallScreen";
import { useReviewFlowBase } from "./useReviewFlow";

/**
 * The rules review as a sub-state of a harness page: `idle -> loading -> diff | conversion -> applying -> idle`.
 *
 * A diff is read-only. A conversion preview carries the plan fingerprint and the one-time token of the file as it
 * is now; `apply` hands exactly those to `apply_rules_conversion`, and a stale or expired pair is rejected by the
 * backend and shown here as an error from which the review can be opened again. There is no UI in this hook.
 */

export type RulesReviewState =
  | { status: "idle" }
  | { status: "loading"; surface: RulesSurfaceId; what: "diff" | "conversion" }
  | { status: "diff"; surface: RulesSurfaceId; diff: RulesDiffView }
  | { status: "conversion"; surface: RulesSurfaceId; preview: RulesConversionPreview }
  | { status: "applying"; surface: RulesSurfaceId; preview: RulesConversionPreview }
  | { status: "error"; surface: RulesSurfaceId; what: "diff" | "conversion" | "apply"; message: string };

const IDLE: RulesReviewState = { status: "idle" };

/**
 * The diff is read inline on the page (the Compare fold-out under the rules cell): while it loads, while it shows and
 * when its preview failed. Everything else (the conversion, its apply, a failed conversion) is a review that takes the
 * page's place.
 */
export function isInlineRulesState(state: RulesReviewState): boolean {
  return state.status === "diff" || ((state.status === "loading" || state.status === "error") && state.what === "diff");
}

export interface UseRulesFlowOptions {
  /** The workspace task runner: action lock, run panel, minimum running time. */
  runWorkspaceTask: RunWorkspaceTask;
  /** Reload what a conversion may have changed on disk. */
  refresh: () => void | Promise<void>;
  /** A conversion that wrote files finished successfully (rollback candidate). */
  onApplied: (result: SetupResult) => void;
}

export interface RulesFlow {
  state: RulesReviewState;
  /** A review (or its loading or error state) is showing, inline or in place of the page. */
  open: boolean;
  /** The diff is showing inline under the rules cell: the page stays, its keys keep working. */
  inline: boolean;
  /** A review has taken the page's place (the conversion and its apply): `open` without the inline diff. */
  reviewing: boolean;
  openDiff: (surface: RulesSurfaceId, mode: RulesDiffMode) => Promise<void>;
  openConversion: (surface: RulesSurfaceId) => Promise<void>;
  /** The diff of the open surface in the other mode. */
  switchDiffMode: () => Promise<void>;
  /** `loading | diff | conversion | error -> idle`. A running apply cannot be cancelled. */
  close: () => void;
  /** Applies the reviewed conversion through the workspace task runner. */
  apply: () => void;
  /** `error -> loading`: the same review again after a stale or expired preview. */
  retry: () => Promise<void>;
}

/** Output-pane text for a finished conversion: the surface line the first word tones, then the transaction. */
export function formatConversionOutput(preview: RulesConversionPreview, result: SetupResult) {
  const title = surfaceTitle(preview.surface);
  const moved = preview.moved_sections.length;
  return formatReceipt({
    fingerprint: preview.plan_fingerprint,
    subject: `convert ${title}`,
    lines: (word, pad) => [
      `${pad(word)}${title}`,
      ...(result.success && moved > 0
        ? [`${pad("kept")}${moved} section${moved === 1 ? "" : "s"} below the END marker: ${preview.moved_sections.join(", ")}`]
        : []),
    ],
    result,
  });
}

export function useRulesFlow({ runWorkspaceTask, refresh, onApplied }: UseRulesFlowOptions): RulesFlow {
  const diffModeRef = useRef<RulesDiffMode>("update");
  const { state, stateRef, runLoad, close, runApply } = useReviewFlowBase<RulesReviewState>({
    idle: IDLE,
    blockLoadWhileLoading: true,
    runWorkspaceTask,
    refresh,
    onApplied,
  });

  const openDiff = useCallback(
    (surface: RulesSurfaceId, mode: RulesDiffMode) =>
      runLoad({
        beforeLoad: () => { diffModeRef.current = mode; },
        loadingState: { status: "loading", surface, what: "diff" },
        load: () => invoke<RulesDiffView>("preview_rules_diff", { surface, mode }),
        onSuccess: diff => ({ status: "diff", surface, diff }),
        onError: message => ({ status: "error", surface, what: "diff", message }),
      }),
    [runLoad],
  );

  const openConversion = useCallback(
    (surface: RulesSurfaceId) =>
      runLoad({
        loadingState: { status: "loading", surface, what: "conversion" },
        load: () => invoke<RulesConversionPreview>("preview_rules_conversion", { surface }),
        onSuccess: preview => ({ status: "conversion", surface, preview }),
        onError: message => ({ status: "error", surface, what: "conversion", message }),
      }),
    [runLoad],
  );

  const switchDiffMode = useCallback(async () => {
    const current = stateRef.current;
    if (current.status !== "diff") return;
    await openDiff(current.surface, current.diff.mode === "edits" ? "update" : "edits");
  }, [openDiff, stateRef]);

  const apply = useCallback(() => {
    const current = stateRef.current;
    if (current.status !== "conversion") return;
    const { surface, preview } = current;
    if (!preview.applicable || !preview.plan_fingerprint || !preview.preview_token) return;
    const { plan_fingerprint: planFingerprint, preview_token: previewToken } = preview;
    const title = surfaceTitle(surface);
    runApply({
      label: `convert ${title}`,
      action: "apply_rules_conversion",
      actionLabel: `apply_rules_conversion ${title}`,
      applyingState: { status: "applying", surface, preview },
      restoreState: { status: "conversion", surface, preview },
      errorState: message => ({ status: "error", surface, what: "apply", message }),
      invokeApply: () => invoke<SetupResult>("apply_rules_conversion", { surface, planFingerprint, previewToken }),
      formatOutput: result => formatConversionOutput(preview, result),
    });
  }, [runApply, stateRef]);

  const retry = useCallback(async () => {
    const current = stateRef.current;
    if (current.status !== "error") return;
    if (current.what === "diff") await openDiff(current.surface, diffModeRef.current);
    else await openConversion(current.surface);
  }, [openDiff, openConversion, stateRef]);

  const open = state.status !== "idle";
  const inline = isInlineRulesState(state);
  return { state, open, inline, reviewing: open && !inline, openDiff, openConversion, switchDiffMode, close, apply, retry };
}
