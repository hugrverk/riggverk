import { SkillSecurity } from "./library/SkillSecurity";
import { SkillPacks, type PackEditor } from "./library/SkillPacks";
import { useEffect, useId, useLayoutEffect, useRef, useState, type KeyboardEvent } from "react";
import type { ActionResult } from "../components/TerminalOutput";
import { redactTerminalOutput } from "../lib/redactTerminalOutput";
import { TButton } from "../ui/TButton";
import { useShellState } from "../shell/ShellState";
import type {
  AgentMetadataResponse,
  AgentSourceContent,
  AgentTargetMeta,
  AnswerStyleChoice,
  AnswerStyleLevel,
  CommentPolicyChoice,
  CommentPolicyLevel,
  ConfigEditorSourceMeta,
  DecisionStyleChoice,
  DecisionStyleLevel,
  OwnRulesChoice,
  OwnRulesSource,
  DocSummary,
  DocumentContent,
  ImportRouting,
  InstallAgent,
  PackLibrary,
  RulesFileContent,
  RulesFileSummary,
  RulesSurfaceId,
  SkillImportPreview,
  SkillChoices,
  SkillImportResult,
  SkillSummary,
} from "../types";
import type { DataFolderVerdict } from "../lib/installationView";
import { IMPORTED_PACK, IMPORTED_SKILL_PREFIX } from "../lib/packSkills";
import { buildEntry } from "./library/entry";
import { GroupView } from "./library/LibraryGroups";
import { LibrarySheet } from "./library/LibrarySheet";
import {
  isRulesConflict,
  LIBRARY_TOPICS,
  packsNeedAttention,
  searchGroups,
  topicGroups,
  type LibraryModelInput,
  type LibraryRow,
  type LibrarySourceType,
  type OpenTarget,
  type RowVerb,
} from "./library/model";
import { CopySkillDialog } from "./library/CopySkillDialog";
import { ImportSkillDialog, type DroppedPaths } from "./library/ImportSkillDialog";
import { RoutingDialog } from "./library/RoutingDialog";
import { importDoneText } from "./library/skillImport";
import { useDroppedPaths } from "./library/useDroppedPaths";
import { NewDocDialog } from "./library/NewDocDialog";
import type { RulesMode } from "./library/RulesEditor";
import { skillCopyProblem, suggestedCopyName } from "./library/skillCopy";
import { useLibraryKeys } from "./library/useLibraryKeys";

export type { LibrarySourceType } from "./library/model";

type Maybe<T> = T | Promise<T>;

export interface LibraryViewProps {
  /** The topic on show (the tab). */
  sourceType: LibrarySourceType;
  onSetSourceType: (type: LibrarySourceType) => Maybe<void>;

  // Docs: personal docs are editable, bundled docs read-only.
  docs: DocSummary[];
  activeDoc: DocumentContent | null;
  onSelectDoc: (id: string) => Maybe<void>;
  onOpenDoc: (id: string) => void;
  docDraft: string;
  docDirty: boolean;
  docSaving: boolean;
  docSaveResult: ActionResult | null;
  onChangeDocDraft: (value: string) => void;
  onSaveDoc: () => unknown;
  onResetDoc: () => void;
  showCreateDoc: boolean;
  createDocTitle: string;
  createDocSlug: string;
  createDocError: string | null;
  createDocCreating: boolean;
  onSetShowCreateDoc: (show: boolean) => void;
  onSetCreateDocTitle: (value: string) => void;
  onSetCreateDocSlug: (value: string) => void;
  /** Creates the doc; resolves with its id when it was created, which then opens in the sheet. */
  onCreateDoc: () => Maybe<string | null | void>;

  // Rules: the bundled base is read-only; in the user's own rules files the refinements below the managed
  // block are editable.
  agentTemplate: DocumentContent | null;
  agentTargets: AgentTargetMeta[];
  rulesFiles: RulesFileSummary[];
  /** The open rules file; null while the bundled base is open. */
  activeRulesSurface: RulesSurfaceId | null;
  activeRulesFile: RulesFileContent | null;
  onSelectRulesFile: (surface: RulesSurfaceId | null) => Maybe<void>;
  onOpenRulesFile: (surface: RulesSurfaceId) => void;
  rulesDraft: string;
  rulesDirty: boolean;
  rulesSaving: boolean;
  rulesSaveResult: ActionResult | null;
  onChangeRulesDraft: (value: string) => void;
  onSaveRules: () => unknown;
  onResetRules: () => void;

  // Skills, agents and configs are read-only here, so they have no draft.
  skills: SkillSummary[];
  activeSkillContent: DocumentContent | null;
  onSelectSkillPreview: (id: string) => Maybe<void>;
  /** The open skill of the personal pack is editable: it has a draft like a personal doc. */
  skillDraft: string;
  skillDirty: boolean;
  skillSaving: boolean;
  skillSaveResult: ActionResult | null;
  onChangeSkillDraft: (value: string) => void;
  onSaveSkill: () => unknown;
  onResetSkill: () => void;
  /**
   * Copies a bundled skill into the personal pack under a new name and resolves with the copy (its id opens in the
   * sheet); rejects with the reason when the backend refuses. Without it the bundled rows and sheets offer no
   * "Edit as my copy".
   */
  onCopySkill?: (name: string, newName: string) => Promise<{ id: string }>;
  /** Skill packs: the packs, their problems and the way to forget one that cannot be read. */
  packLibrary?: PackLibrary | null;
  packEditor?: PackEditor;
  packError?: string | null;
  /** Resolves true once the pack is forgotten; its row is then gone and focus moves to the next one. */
  onForgetPack?: (name: string) => void | boolean | Promise<boolean | void>;
  /**
   * Uses a pack's skill in place of the bundled skill of its name (`pack` set; asks first), or the bundled one again
   * (`pack` null). Without it no pack row offers "Use mine…" or "Use bundled".
   */
  onPreferPackSkill?: (name: string, pack: string | null) => void | boolean | Promise<boolean | void>;
  /** The disabled skills and which skills name which. */
  skillChoices?: SkillChoices | null;
  /**
   * Disables (asking first) or enables skills for every harness; resolves true once saved. Without it no row offers
   * Disable or Enable and there is no `:disable` or `:enable`.
   */
  onSetSkillsEnabled?: (names: string[], enabled: boolean) => Promise<boolean>;
  /** Turns every bundled skill off or on (`Disable all`, `Enable all`, `:disable --bundled`). */
  onSetBundledEnabled?: (enabled: boolean) => Promise<boolean>;
  /** How much agents comment code; null while it could not be read (Rules then shows no "Code comments"). */
  commentPolicy?: CommentPolicyChoice | null;
  /** Chooses the comment policy for every harness; resolves true once saved. Without it no level offers Use. */
  onSetCommentPolicy?: (level: CommentPolicyLevel) => Promise<boolean>;
  /** How agents word their answers; null while it could not be read (Rules then shows no "Answer style"). */
  answerStyle?: AnswerStyleChoice | null;
  /** Chooses the answer style for every harness; resolves true once saved. Without it no level offers Use. */
  onSetAnswerStyle?: (level: AnswerStyleLevel) => Promise<boolean>;
  /** How agents put the user's decisions; null while it could not be read (Rules then shows no "Decisions"). */
  decisionStyle?: DecisionStyleChoice | null;
  /** Chooses the decision style for every harness; resolves true once saved. Without it no level offers Use. */
  onSetDecisionStyle?: (level: DecisionStyleLevel) => Promise<boolean>;
  ownRules?: OwnRulesChoice | null;
  onSetOwnRules?: (source: OwnRulesSource | null) => Promise<boolean>;
  /**
   * Skill import: preview copies the dropped or given paths into private staging; commit publishes the previewed
   * copy into pack:imported and lists the packs again. Without them there is no "Import skill…".
   */
  onDefinitionsChanged?: () => void;
  onPreviewImport?: (paths: string[]) => Promise<SkillImportPreview>;
  onCommitImport?: (token: string, selection: string[], renames: Record<string, string>, routing: ImportRouting) => Promise<SkillImportResult>;
  /** Saves (or with null removes) an imported skill's routing line; resolves with the notice, throws a refusal. */
  onSetImportedRouting?: (name: string, when: string | null) => Promise<string>;
  /** Asks first; resolves with the notice once done, or null when the user said no or it failed. */
  onRemoveImport?: (name: string) => Promise<string | null>;
  onUndoImport?: () => Promise<string | null>;

  agentSources: AgentMetadataResponse[];
  activeAgentContent: AgentSourceContent | null;
  onSelectAgent: (id: string) => Maybe<void>;

  configTemplateContent: DocumentContent | null;
  activeConfigTargetId: string;
  configTargets: AgentTargetMeta[];
  onSelectConfigTarget: (targetId: string) => void;
  configEditorSources: ConfigEditorSourceMeta[];
  activeConfigSourceType: string;
  onSelectConfigSource: (sourceType: string) => void;
  configEditorSourceContent: DocumentContent | null;

  // Common
  dataFolderOk: boolean;
  dataFolderVerdict?: DataFolderVerdict;
  showConfigs: boolean;
  /** Goes to a harness page, where a rules conflict is decided. */
  onOpenHarnessView?: (harness: InstallAgent) => void;
  /**
   * The app's leave guard for unsaved edits: resolves true when the caller may go on (nothing was unsaved, or the
   * edits were discarded or saved), false for "Keep editing". Without it nothing is guarded.
   */
  onConfirmLeave?: () => Promise<boolean>;
  /** Why the open item could not be read; the sheet shows it in place of "Loading…". */
  itemLoadError?: string | null;
}

interface SheetState {
  target: OpenTarget;
  /** Shown in the header until the item has loaded. */
  title: string;
  /** The topic that was on show when the sheet opened: a later topic change from outside closes it, an earlier one does not. */
  topic: LibrarySourceType;
}

/**
 * Library, in the manner of System Settings: a search field, a row of topics, and the topic's items as grouped boxes
 * of rows with their verbs. Opening an item drops a sheet over the content; edits stay in the controller's drafts
 * and every way out of them goes through one guard (`onConfirmLeave`). Search crosses all topics.
 */
export function LibraryView(props: LibraryViewProps) {
  const { sourceType, dataFolderOk, showConfigs, onConfirmLeave } = props;
  const rootRef = useRef<HTMLElement>(null);
  const sheetRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const { notify } = useShellState();
  const ids = useId();

  const [query, setQuery] = useState("");
  const [sheet, setSheet] = useState<SheetState | null>(null);
  const [rulesMode, setRulesMode] = useState<RulesMode>("refinements");
  /** The row (or group button) that opened the sheet, for focus to return to. */
  const returnKeyRef = useRef<string | null>(null);
  /** The "Edit as my copy" dialog: the bundled skill, the name typed, the backend's refusal, and a copy under way. */
  const [copy, setCopy] = useState<{ source: string; name: string; error: string | null; busy: boolean } | null>(null);
  /** The "Import skill…" dialog, with the paths a drop opened it with. */
  const [importing, setImporting] = useState<{ dropped: DroppedPaths | null } | null>(null);
  /** The imported skill whose "Routing…" dialog is open. */
  const [routingName, setRoutingName] = useState<string | null>(null);
  const [dragging, setDragging] = useState(false);
  const dropSeq = useRef(0);
  const searching = query.trim() !== "";

  // A native modal makes its opener inert until React has removed the dialog.
  const dialogOpenerRef = useRef<Element | null>(null);
  const dialogOpen = props.showCreateDoc || !!copy || !!importing || !!routingName;
  useLayoutEffect(() => {
    if (dialogOpen) return;
    const opener = dialogOpenerRef.current;
    dialogOpenerRef.current = null;
    if (opener instanceof HTMLElement && opener.isConnected) opener.focus();
  }, [dialogOpen]);

  const confirmLeave = async (): Promise<boolean> => (onConfirmLeave ? onConfirmLeave() : true);

  // A second mutation would invalidate the saved revision under an open selection.
  const canChangeCatalog = !props.packEditor?.draft && !props.packEditor?.busy;
  const input: LibraryModelInput = {
    dataFolderOk,
    dataFolderVerdict: props.dataFolderVerdict,
    docs: props.docs,
    agentTemplateLoaded: props.agentTemplate !== null,
    rulesFiles: props.rulesFiles,
    skills: props.skills,
    agentSources: props.agentSources,
    configTargets: props.configTargets,
    configEditorSources: props.configEditorSources,
    packLibrary: props.packLibrary ?? null,
    packError: props.packError ?? null,
    skillChoices: props.skillChoices ?? null,
    canToggleSkills: canChangeCatalog && props.onSetSkillsEnabled !== undefined,
    canCopySkill: canChangeCatalog && props.onCopySkill !== undefined,
    canForgetPack: canChangeCatalog && props.onForgetPack !== undefined,
    canPreferPackSkill: canChangeCatalog && props.onPreferPackSkill !== undefined,
    canOpenHarness: props.onOpenHarnessView !== undefined,
    canImportSkill: canChangeCatalog && props.onPreviewImport !== undefined && props.onCommitImport !== undefined,
    commentPolicy: props.commentPolicy ?? null,
    canSetCommentPolicy: props.onSetCommentPolicy !== undefined,
    answerStyle: props.answerStyle ?? null,
    canSetAnswerStyle: props.onSetAnswerStyle !== undefined,
    decisionStyle: props.decisionStyle ?? null,
    canSetDecisionStyle: props.onSetDecisionStyle !== undefined,
    ownRules: props.ownRules ?? null,
    canSetOwnRules: props.onSetOwnRules !== undefined,
  };

  const topics = LIBRARY_TOPICS.filter(topic => topic.id !== "configs" || showConfigs);
  const topicId = topics.some(topic => topic.id === sourceType) ? sourceType : topics[0]!.id;
  const groups = searching ? [] : topicGroups(topicId, input);
  const results = searching ? searchGroups(query, input).filter(section => section.topic !== "configs" || showConfigs) : [];

  const entry = sheet ? buildEntry(props, sheet.target) : null;

  // ---- the sheet ----

  const openTarget = async (target: OpenTarget, title: string, returnKey: string | null) => {
    if (!(await confirmLeave())) return;
    returnKeyRef.current = returnKey;
    setRulesMode("refinements");
    setSheet({ target, title, topic: sourceType });
    switch (target.kind) {
      case "doc":
        void props.onSelectDoc(target.id);
        break;
      case "rules":
        void props.onSelectRulesFile(target.surface);
        break;
      case "base":
        void props.onSelectRulesFile(null);
        break;
      case "skill":
        void props.onSelectSkillPreview(target.id);
        break;
      case "agent":
        void props.onSelectAgent(target.id);
        break;
      case "config":
        if (props.activeConfigTargetId !== target.targetId) props.onSelectConfigTarget(target.targetId);
        if (target.sourceId) props.onSelectConfigSource(target.sourceId);
        break;
    }
  };

  const requestClose = async () => {
    if (!(await confirmLeave())) return;
    setSheet(null);
  };

  // Closing hands focus back to the row that opened the sheet (or the selected tab when that row is gone).
  const hadSheet = useRef(false);
  useLayoutEffect(() => {
    if (hadSheet.current && sheet === null) {
      const root = rootRef.current;
      const key = returnKeyRef.current;
      const row = key ? Array.from(root?.querySelectorAll<HTMLElement>("[data-row-key]") ?? []).find(el => el.dataset.rowKey === key) : null;
      const target = row?.querySelector<HTMLElement>("[data-row-primary]") ?? root?.querySelector<HTMLElement>('[role="tab"][tabindex="0"]');
      target?.focus();
    }
    hadSheet.current = sheet !== null;
  }, [sheet]);

  // Forgetting a pack removes its row, and the focus on it goes with it: it moves to the row that took its place (or
  // the one before it, or the selected tab when no row is left) instead of dropping to the page. It runs once the
  // forget has finished (`forgotten` ticks after the new pack list is in), not on the prop, which a caller may mutate.
  const forgetFocusIndex = useRef<number | null>(null);
  const [forgotten, setForgotten] = useState(0);
  useEffect(() => {
    const index = forgetFocusIndex.current;
    if (index === null) return;
    forgetFocusIndex.current = null;
    const active = document.activeElement;
    // Focus still on something live (a dialog that is closing counts as gone) stays where it is.
    if (active && active !== document.body && active.isConnected && !active.closest("dialog:not([open])")) return;
    const rows = Array.from(rootRef.current?.querySelectorAll<HTMLElement>("[data-row-key]") ?? []);
    const target = rows[Math.min(index, rows.length - 1)]?.querySelector<HTMLElement>("[data-row-primary]") ?? rootRef.current?.querySelector<HTMLElement>('[role="tab"][tabindex="0"]');
    target?.focus();
  }, [forgotten]);

  // Switching topic replaces the rows, and focus on one of them goes with it: it lands on the selected tab, so the
  // next key still reaches the Library. Focus on a tab follows the selection too.
  const previousTopicId = useRef(topicId);
  useEffect(() => {
    if (previousTopicId.current === topicId) return;
    previousTopicId.current = topicId;
    const active = document.activeElement;
    if (!active || active === document.body || !active.isConnected || active.getAttribute("role") === "tab") {
      rootRef.current?.querySelector<HTMLElement>('[role="tab"][tabindex="0"]')?.focus();
    }
  }, [topicId]);

  // A topic change from outside (`:library skills`) closes the sheet; opening a config from a search result does not.
  // This runs after the commit, so a sheet opened in the meantime (it already carries the new topic) must survive it.
  const previousTopic = useRef(sourceType);
  useEffect(() => {
    if (previousTopic.current === sourceType) return;
    previousTopic.current = sourceType;
    setSheet(current => (current && current.topic !== sourceType ? null : current));
  }, [sourceType]);

  // A save that finishes is also a notice, for when the sheet has already closed (Save and continue).
  const wasSaving = useRef({ doc: false, rules: false, skill: false });
  useEffect(() => {
    const before = wasSaving.current;
    if (before.doc && !props.docSaving && props.docSaveResult?.success) {
      notify(redactTerminalOutput(props.docSaveResult.stdout) || "saved", { tone: "ok" });
    }
    if (before.rules && !props.rulesSaving && props.rulesSaveResult?.success) {
      notify(redactTerminalOutput(props.rulesSaveResult.stdout) || "saved", { tone: "ok" });
    }
    if (before.skill && !props.skillSaving && props.skillSaveResult?.success) {
      notify(props.skillSaveResult.stdout === "unchanged" ? "no changes to save" : "Saved · Update installs it", { tone: "ok" });
    }
    wasSaving.current = { doc: props.docSaving, rules: props.rulesSaving, skill: props.skillSaving };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [props.docSaving, props.rulesSaving, props.skillSaving]);

  // ---- topics and search ----

  const focusSearch = () => {
    searchRef.current?.focus();
    searchRef.current?.select();
  };

  const chooseTopic = async (id: LibrarySourceType) => {
    if (id === topicId && searching && props.packEditor?.draft) {
      setQuery("");
      return;
    }
    if (!(await confirmLeave())) return;
    setQuery("");
    setSheet(null);
    await props.onSetSourceType(id);
  };

  const stepTopic = (delta: number) => {
    const index = Math.max(0, topics.findIndex(topic => topic.id === topicId));
    void chooseTopic(topics[(index + delta + topics.length) % topics.length]!.id);
  };

  // WebKit can leave focus on the pane after a pointer click. Keyboard commands
  // use the element that had focus before the asynchronous leave check.
  const openNewDoc = async (opener = document.activeElement) => {
    if (!(await confirmLeave())) return;
    dialogOpenerRef.current = opener;
    props.onSetCreateDocTitle("");
    props.onSetCreateDocSlug("");
    props.onSetShowCreateDoc(true);
  };

  const closeNewDoc = () => {
    props.onSetShowCreateDoc(false);
  };

  const createDoc = async () => {
    const id = await props.onCreateDoc();
    if (typeof id !== "string") return;
    dialogOpenerRef.current = null;
    returnKeyRef.current = `docs/doc:${id}`;
    setRulesMode("refinements");
    setSheet({ target: { kind: "doc", id }, title: props.createDocTitle.trim() || "New doc", topic: sourceType });
  };

  /** `source` is a bundled skill's name or an imported skill's id (`pack:imported/<name>`). */
  const openCopy = (source: string) => {
    dialogOpenerRef.current = document.activeElement;
    setCopy({ source, name: suggestedCopyName(source.replace(IMPORTED_SKILL_PREFIX, "")), error: null, busy: false });
  };

  const openImport = (dropped: DroppedPaths | null = null, opener = document.activeElement) => {
    dialogOpenerRef.current = opener;
    setImporting({ dropped });
  };

  const openRouting = (name: string) => {
    dialogOpenerRef.current = document.activeElement;
    setRoutingName(name);
  };

  const closeRouting = () => {
    setRoutingName(null);
  };

  const closeImport = () => {
    setImporting(null);
  };

  // Paths dropped onto the window while the Packs topic (or the import dialog) is on show are previewed for import.
  const importAvailable = input.canImportSkill && dataFolderOk;
  const importedPack = props.packLibrary?.packs.find(pack => pack.name === IMPORTED_PACK);
  const dropTarget = importAvailable && (importing !== null || (topicId === "packs" && !searching && sheet === null && copy === null && routingName === null && !props.showCreateDoc));
  useDroppedPaths(
    dropTarget,
    paths => {
      const dropped = { paths, seq: ++dropSeq.current };
      if (importing) setImporting({ dropped });
      else openImport(dropped);
    },
    setDragging,
  );

  const runImportVerb = (run: (() => Promise<string | null>) | undefined) => {
    void run?.().then(message => {
      if (message) notify(message, { tone: "ok" });
    });
  };

  const closeCopy = () => {
    if (copy?.busy) return;
    setCopy(null);
  };

  const createCopy = async () => {
    if (!copy || !props.onCopySkill || copy.busy) return;
    const { source, name } = copy;
    setCopy({ ...copy, busy: true, error: null });
    try {
      const made = await props.onCopySkill(source, name);
      dialogOpenerRef.current = null;
      setCopy(null);
      // The new skill opens for editing; the bundled sheet it was made from is replaced.
      setSheet(null);
      await openTarget({ kind: "skill", id: made.id }, name, `skills/skill:${made.id}`);
    } catch (error) {
      const text = String(error instanceof Error ? error.message : error);
      setCopy(current => (current ? { ...current, busy: false, error: text } : current));
    }
  };

  /** What `:disable` and `:enable` may name, while skills can be toggled at all. */
  function skillToggle() {
    const choices = props.skillChoices;
    const onSet = props.onSetSkillsEnabled;
    if (!canChangeCatalog || !onSet || !choices || choices.problem) return null;
    const disabled = new Set(choices.disabled.map(entry => entry.name));
    const disableable = props.skills
      .filter(skill => skill.packState === undefined || skill.packState === "active")
      .map(skill => skill.name)
      .filter(name => !disabled.has(name));
    return {
      disableable: [...new Set(disableable)].sort(),
      enableable: [...disabled].sort(),
      set: onSet,
      setBundled: props.packLibrary && !props.packLibrary.record_problem ? props.onSetBundledEnabled : undefined,
    };
  }

  const { onRootKeyDown } = useLibraryKeys({
    rootRef,
    sheetRef,
    sheetOpen: sheet !== null,
    entry,
    focusSearch,
    stepTopic,
    newDoc: dataFolderOk && sheet === null ? () => void openNewDoc() : null,
    requestClose,
    skillToggle: skillToggle(),
  });

  const runVerb = (scope: string) => (row: LibraryRow, verb: RowVerb) => {
    const action = verb.action;
    switch (action.type) {
      case "disable":
        void props.onSetSkillsEnabled?.([action.name], false);
        break;
      case "enable":
        void props.onSetSkillsEnabled?.([action.name], true);
        break;
      case "comment-policy":
        void props.onSetCommentPolicy?.(action.level).then(saved => {
          if (saved) notify(`Code comments: ${row.name} · the next Update changes your rules`, { tone: "ok" });
        });
        break;
      case "answer-style":
        void props.onSetAnswerStyle?.(action.level).then(saved => {
          if (saved) notify(`Answer style: ${row.name} · the next Update changes your rules`, { tone: "ok" });
        });
        break;
      case "own-rules":
        void props.onSetOwnRules?.(action.source).then(saved => {
          if (saved) notify(`Your own rules: ${row.name} · the next Update changes your rules`, { tone: "ok" });
        });
        break;
      case "decision-style":
        void props.onSetDecisionStyle?.(action.level).then(saved => {
          if (saved) notify(`Decisions: ${row.name} · the next Update changes your rules`, { tone: "ok" });
        });
        break;
      case "open":
        void openTarget(action.target, row.name, `${scope}/${row.key}`);
        break;
      case "harness":
        props.onOpenHarnessView?.(action.harness);
        break;
      case "copy":
        openCopy(action.skill);
        break;
      case "routing":
        openRouting(action.name);
        break;
      case "reimport":
        openImport({ paths: [action.source], seq: ++dropSeq.current });
        break;
      case "remove-import": {
        const name = action.name;
        runImportVerb(props.onRemoveImport && (() => props.onRemoveImport!(name)));
        break;
      }
      case "undo-import":
        runImportVerb(props.onUndoImport);
        break;
      case "prefer":
        void props.onPreferPackSkill?.(action.name, action.pack);
        break;
      case "unprefer":
        void props.onPreferPackSkill?.(action.name, null);
        break;
      case "forget": {
        const rows = Array.from(rootRef.current?.querySelectorAll<HTMLElement>("[data-row-key]") ?? []);
        forgetFocusIndex.current = Math.max(0, rows.findIndex(el => el.dataset.rowKey === `${scope}/${row.key}`));
        void Promise.resolve(props.onForgetPack?.(action.pack)).then(done => {
          if (done === true) setForgotten(count => count + 1);
          else forgetFocusIndex.current = null;
        });
        break;
      }
    }
  };

  const onTabKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
    const edge = event.key === "Home" ? 0 : event.key === "End" ? topics.length - 1 : null;
    if (!step && edge === null) return;
    event.preventDefault();
    const tabs = Array.from(event.currentTarget.querySelectorAll<HTMLElement>('[role="tab"]'));
    const current = Math.max(0, tabs.indexOf(document.activeElement as HTMLElement));
    tabs[edge ?? (current + step + tabs.length) % tabs.length]?.focus();
  };

  const onSearchKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Escape") {
      event.preventDefault();
      if (query !== "") setQuery("");
      else rootRef.current?.querySelector<HTMLElement>('[role="tab"][tabindex="0"]')?.focus();
    } else if (event.key === "ArrowDown") {
      event.preventDefault();
      rootRef.current?.querySelector<HTMLElement>("[data-row-primary]")?.focus();
    }
  };

  const rulesAttention = dataFolderOk && props.rulesFiles.some(isRulesConflict);
  const packsAttention = packsNeedAttention(props.packLibrary ?? null, props.packError ?? null);
  const selectedTab = searching ? null : topicId;
  const focusTab = selectedTab ?? topics[0]!.id;

  return (
    <section
      ref={rootRef}
      className="screen library"
      data-pane-id="library"
      data-pane-default=""
      data-keyscope="pane"
      aria-label="Library"
      tabIndex={-1}
      onKeyDown={onRootKeyDown}
    >
      <div className="lib-main" inert={sheet !== null}>
        <div className="lib-top">
          <div className="lib-topics" role="tablist" aria-label="Library topics" onKeyDown={onTabKeyDown}>
            {topics.map(topic => {
              const attention = (topic.id === "rules" && rulesAttention) || (topic.id === "packs" && packsAttention);
              const noteId = `${ids}-note-${topic.id}`;
              return (
                <button
                  key={topic.id}
                  type="button"
                  role="tab"
                  id={`${ids}-tab-${topic.id}`}
                  className="lib-tab"
                  aria-selected={selectedTab === topic.id}
                  aria-controls={`${ids}-panel`}
                  aria-describedby={attention ? noteId : undefined}
                  tabIndex={focusTab === topic.id ? 0 : -1}
                  data-pane-primary={focusTab === topic.id ? "" : undefined}
                  onClick={() => void chooseTopic(topic.id)}
                >
                  {topic.label}
                  {attention && <i className={topic.id === "rules" ? "lib-sq" : "lib-ring"} aria-hidden="true" />}
                </button>
              );
            })}
          </div>
          <input
            ref={searchRef}
            className="lib-search"
            type="search"
            value={query}
            placeholder="Search all topics"
            aria-label="Search all topics"
            autoComplete="off"
            spellCheck={false}
            onChange={event => setQuery(event.target.value)}
            onKeyDown={onSearchKeyDown}
          />
        </div>
        {/* What the marks on the tabs mean, for the tabs' accessible descriptions. */}
        {rulesAttention && <span id={`${ids}-note-rules`} className="visually-hidden">Needs your decision</span>}
        {packsAttention && <span id={`${ids}-note-packs`} className="visually-hidden">A pack needs attention</span>}
        {searching && props.packEditor?.draft && (
          <button type="button" className="lib-resume-pack" onClick={() => {
            setQuery("");
            document.getElementById(`${ids}-tab-packs`)?.focus();
          }}>Unsaved skill selection · Return to Packs</button>
        )}
        {dragging && !importing && (
          <p className="lib-drop-cue" role="status">Drop to preview the import into pack:imported</p>
        )}
        <div
          key={topicId}
          className="lib-scroll"
          id={`${ids}-panel`}
          role={searching ? "region" : "tabpanel"}
          aria-label={searching ? "Search results" : undefined}
          aria-labelledby={searching ? undefined : `${ids}-tab-${topicId}`}
        >
          {topicId === "packs" && !searching && (
            <div className="skill-packs">
              <SkillSecurity
                onImport={importAvailable ? () => openImport() : undefined}
                onDefinitionsChanged={props.onDefinitionsChanged}
                catalogBusy={!canChangeCatalog}
              />
            </div>
          )}
          {topicId === "packs" && props.packEditor && dataFolderOk && props.packLibrary && props.skillChoices && (
            <div hidden={searching}>
              <SkillPacks editor={props.packEditor} choices={props.skillChoices} packs={props.packLibrary} />
            </div>
          )}
          {searching ? (
            results.length === 0 ? (
              <div className="lib-empty">
                <p role="status">Nothing matches “{query.trim()}”.</p>
                <TButton keys={[]} onClick={() => {
                  setQuery("");
                  searchRef.current?.focus();
                }}>Clear search</TButton>
              </div>
            ) : (
              results.map(section => (
                <div key={section.topic} className="lib-section">
                  <h2 className="lib-topic-head">{section.label}</h2>
                  {section.groups.map(group => (
                    <GroupView
                      key={group.key}
                      group={group}
                      scope={section.topic}
                      onVerb={runVerb(section.topic)}
                      onGroupAction={() => {}}
                    />
                  ))}
                </div>
              ))
            )
          ) : (
            groups.map(group => (
              <GroupView
                key={group.key}
                group={group}
                scope={topicId}
                onVerb={runVerb(topicId)}
                onGroupAction={(id, trigger) => {
                  if (id === "disable-bundled" || id === "enable-bundled") void props.onSetBundledEnabled?.(id === "enable-bundled");
                  else void openNewDoc(trigger);
                }}
              />
            ))
          )}
        </div>
      </div>

      {sheet && (
        <LibrarySheet
          title={sheet.title}
          entry={entry}
          loadError={props.itemLoadError ?? null}
          sheetRef={sheetRef}
          rulesMode={rulesMode}
          onRulesMode={setRulesMode}
          onRequestClose={() => void requestClose()}
          onCopySkill={input.canCopySkill ? openCopy : undefined}
          onOpenHarness={props.onOpenHarnessView}
        />
      )}

      {copy && (
        <CopySkillDialog
          source={copy.source.replace(IMPORTED_SKILL_PREFIX, "")}
          origin={copy.source.startsWith(IMPORTED_SKILL_PREFIX) ? "imported" : "bundled"}
          name={copy.name}
          problem={skillCopyProblem(copy.name, props.skills)}
          error={copy.error}
          creating={copy.busy}
          onChangeName={name => setCopy({ ...copy, name, error: null })}
          onCreate={() => void createCopy()}
          onClose={closeCopy}
        />
      )}

      {importing && props.onPreviewImport && props.onCommitImport && (
        <ImportSkillDialog
          dropped={importing.dropped}
          dragging={dragging}
          skills={props.skills}
          skillChoices={props.skillChoices}
          routingLines={importedPack?.routing ?? []}
          onPreview={props.onPreviewImport}
          onCommit={props.onCommitImport}
          onDone={result => {
            closeImport();
            notify(importDoneText(result, props.skills), { tone: "ok" });
          }}
          onClose={closeImport}
        />
      )}

      {routingName && props.onSetImportedRouting && (
        <RoutingDialog
          name={routingName}
          description={props.skills.find(skill => skill.id === `${IMPORTED_SKILL_PREFIX}${routingName}`)?.description ?? ""}
          lines={importedPack?.routing ?? []}
          problem={importedPack?.routing_problem ?? null}
          onSave={async when => {
            const message = await props.onSetImportedRouting!(routingName, when);
            notify(message, { tone: "ok" });
            return message;
          }}
          onClose={closeRouting}
        />
      )}

      {props.showCreateDoc && (
        <NewDocDialog
          title={props.createDocTitle}
          slug={props.createDocSlug}
          error={props.createDocError}
          creating={props.createDocCreating}
          onChangeTitle={(title, slug) => {
            props.onSetCreateDocTitle(title);
            props.onSetCreateDocSlug(slug);
          }}
          onCreate={() => void createDoc()}
          onClose={closeNewDoc}
        />
      )}
    </section>
  );
}
