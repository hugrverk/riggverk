import type { EffectiveSkillLoadsState } from "../hooks/useEffectiveSkillLoads";
import type { InstallationOverview } from "../hooks/useInstallationOverview";
import type { InstallScreen, RunWorkspaceTask } from "../hooks/useInstallScreen";
import type { DataFolderVerdict } from "../lib/installationView";
import type { SettingsSaveStatus } from "../lib/settingsDraft";
import type { AgentTargetMeta, ApplyProgress, AppSettings, SetupResult } from "../types";

/** What the Overview and harness pages read of the running task (the run panel itself lives in the app frame). */
export interface PageOutputProps {
  wsLogCompletedAt: number | null;
  /** Label of the workspace task in flight, or null. */
  wsRunning: string | null;
  /** What the backend last reported for that task (backup/apply counts, current file), or null. */
  wsProgress?: ApplyProgress | null;
  dataFolderOk: boolean;
  /** Why `dataFolderOk` is false. Without it, a false `dataFolderOk` means unusable. */
  dataFolderVerdict?: DataFolderVerdict;
}

/** Installation state, the install review and the rollback path, shared by the Start and harness pages. */
export interface PageInstallProps {
  overview: InstallationOverview;
  install: InstallScreen;
  /** Where backups are written, for the note under the plan. */
  backupRoot: string | null;
  /** Transaction the last install or uninstall left, if it can still be rolled back. */
  rollbackTransactionId: string | null;
  /** Reload workspace status, installation state and backups. */
  onRefresh: () => void;
}

/** What converting a rules file needs from the app: it runs and reports like an install. */
export interface PageRulesProps {
  /** The workspace task runner: action lock, run panel, minimum running time. */
  runWorkspaceTask: RunWorkspaceTask;
  /** Reload what a conversion may have changed on disk. */
  refreshAfterApply: () => void | Promise<void>;
  /** A conversion wrote files: the transaction `z` rolls back. */
  onApplied: (result: SetupResult) => void;
}

/** Props every harness page (Codex, OpenCode, Cursor, Claude) receives from the app shell. */
export interface HarnessViewProps extends PageOutputProps, PageInstallProps, PageRulesProps {
  appSettings: AppSettings | null;
  /** Which skill copies each enabled harness loads: the `skill loads` rows and the skills row's duplicate count. */
  skillLoads: EffectiveSkillLoadsState;
  agentTargets: AgentTargetMeta[];
  settingsSaveStatus: SettingsSaveStatus;
  onToggleTarget: (id: string) => void;
  /** Undo the update a review just applied: a dry run, a confirm, then the rollback. Without it the done review offers no Undo. */
  onUndo?: (transactionId: string) => void;
}
