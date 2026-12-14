import type { PackDraft } from "../lib/skillPacks";
import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState, type MutableRefObject } from "react";
import type { ActionResult } from "../components/TerminalOutput";
import { invokeOpen } from "../lib/invokeOpen";
import { useConfirm, useConfirmChoice } from "../components/ConfirmDialog";
import { createSaveOperationTracker } from "../lib/editorSaveOperation";
import { isLibraryDirty, isPersonalDoc } from "../lib/libraryDirtyGuards";
import { bundledToggle } from "../lib/bundledSkills";
import { PERSONAL_SKILL_PREFIX, packSkillSummaries } from "../lib/packSkills";
import type { LibrarySourceType } from "../views/LibraryView";
import type {
  AgentMetadataListResponse,
  AgentMetadataResponse,
  AgentSourceContent,
  ConfigEditorSourceMeta,
  DocSummary,
  DocumentContent,
  ImportRouting,
  PackLibrary,
  PackSkillCopy,
  SkillImportPreview,
  SkillImportResult,
  RulesFileContent,
  RulesFileSummary,
  RulesSurfaceId,
  SkillChoices,
  CommentPolicyChoice,
  CommentPolicyLevel,
  AnswerStyleChoice,
  AnswerStyleLevel,
  DecisionStyleChoice,
  DecisionStyleLevel,
  OwnRulesChoice,
  OwnRulesSource,
  SkillSummary,
} from "../types";

/** What the backend says when the user's text in a rules file changed after it was opened. */
const RULES_CHANGED_ON_DISK = "changed on disk";

const BUNDLED_CONFIG_TARGET_IDS = new Set(["opencode_config"]);

export interface LibraryControllerDeps {
  setError: (message: string | null) => void;
  workspaceLoadGenerationRef: MutableRefObject<number>;
  isWorkspaceLoadCurrent: (generation: number) => boolean;
  isInvalidWorkspaceError: (e: unknown) => boolean;
  view: string;
  /** A Library action changed the skill packs, and with them what the next Update installs. */
  onPacksChanged?: () => void;
}

export function useLibraryController({
  setError,
  workspaceLoadGenerationRef,
  isWorkspaceLoadCurrent,
  isInvalidWorkspaceError,
  view,
  onPacksChanged,
}: LibraryControllerDeps) {
  const confirm = useConfirm();
  const choose = useConfirmChoice();
  const [skills, setSkills] = useState<SkillSummary[]>([]);
  const [skillsLoaded, setSkillsLoaded] = useState(false);
  const [packLibrary, setPackLibrary] = useState<PackLibrary | null>(null);
  const [packError, setPackError] = useState<string | null>(null);
  /** The disabled skills and which skills name which; null while they could not be listed. */
  const [skillChoices, setSkillChoices] = useState<SkillChoices | null>(null);
  /** How much agents comment code; null while it could not be read. */
  const [commentPolicy, setCommentPolicyState] = useState<CommentPolicyChoice | null>(null);
  /** The latest comment policy read: an earlier one that answers later never overwrites it. */
  const commentPolicyLoadSeqRef = useRef(0);
  /** How agents word their answers; null while it could not be read. */
  const [answerStyle, setAnswerStyleState] = useState<AnswerStyleChoice | null>(null);
  /** The latest answer style read: an earlier one that answers later never overwrites it. */
  const answerStyleLoadSeqRef = useRef(0);
  /** How agents put the user's decisions; null while it could not be read. */
  const [decisionStyle, setDecisionStyleState] = useState<DecisionStyleChoice | null>(null);
  const [ownRules, setOwnRulesState] = useState<OwnRulesChoice | null>(null);
  const ownRulesLoadSeqRef = useRef(0);
  /** The latest decision style read: an earlier one that answers later never overwrites it. */
  const decisionStyleLoadSeqRef = useRef(0);
  const [activeSkillId, setActiveSkillId] = useState<string | null>(null);
  const [activeSkillContent, setActiveSkillContent] = useState<DocumentContent | null>(null);
  const activeSkillIdRef = useRef<string | null>(null);
  const activeSkillContentIdRef = useRef<string | null>(null);
  // The open skill of the user's own pack is the third item with a draft.
  const [skillDraft, setSkillDraft] = useState("");
  const [skillDirty, setSkillDirtyState] = useState(false);
  const skillDirtyRef = useRef(false);
  const setSkillDirty = useCallback((value: boolean) => {
    skillDirtyRef.current = value;
    setSkillDirtyState(value);
  }, []);
  // The drafts as they are now, for a save that settles after the user kept typing.
  const skillDraftRef = useRef(skillDraft);
  skillDraftRef.current = skillDraft;
  const [skillSaving, setSkillSaving] = useState(false);
  const [skillSaveResult, setSkillSaveResult] = useState<ActionResult | null>(null);
  const skillSaveOpRef = useRef(createSaveOperationTracker());

  const [docs, setDocs] = useState<DocSummary[]>([]);
  const [activeDoc, setActiveDoc] = useState<DocumentContent | null>(null);
  const activeDocIdRef = useRef<string | null>(null);
  const [docDraft, setDocDraft] = useState("");
  const [docDirty, setDocDirtyState] = useState(false);
  // The guards read the refs: a discard or a save that has just settled must not ask a second time while React has
  // not rendered the new state yet.
  const docDirtyRef = useRef(false);
  const setDocDirty = useCallback((value: boolean) => {
    docDirtyRef.current = value;
    setDocDirtyState(value);
  }, []);
  const docDraftRef = useRef(docDraft);
  docDraftRef.current = docDraft;
  const [docSaving, setDocSaving] = useState(false);
  const [docSaveResult, setDocSaveResult] = useState<ActionResult | null>(null);
  const [showCreateDoc, setShowCreateDoc] = useState(false);
  const [createDocTitle, setCreateDocTitle] = useState("");
  const [createDocSlug, setCreateDocSlug] = useState("");
  const [createDocError, setCreateDocError] = useState<string | null>(null);
  const [createDocCreating, setCreateDocCreating] = useState(false);

  // The bundled rules base, agents and configs are read-only in the Library: loaded, never drafted.
  const [agentTemplate, setAgentTemplate] = useState<DocumentContent | null>(null);

  // The user's rules files: only the refinements below the managed block are drafted and saved.
  const [rulesFiles, setRulesFiles] = useState<RulesFileSummary[]>([]);
  /** The open rules file; null while the bundled base row is open. */
  const [activeRulesSurface, setActiveRulesSurface] = useState<RulesSurfaceId | null>(null);
  const activeRulesSurfaceRef = useRef<RulesSurfaceId | null>(null);
  const [activeRulesFile, setActiveRulesFile] = useState<RulesFileContent | null>(null);
  const [rulesDraft, setRulesDraft] = useState("");
  const [rulesDirty, setRulesDirtyState] = useState(false);
  const rulesDirtyRef = useRef(false);
  const setRulesDirty = useCallback((value: boolean) => {
    rulesDirtyRef.current = value;
    setRulesDirtyState(value);
  }, []);
  const rulesDraftRef = useRef(rulesDraft);
  rulesDraftRef.current = rulesDraft;
  const [rulesSaving, setRulesSaving] = useState(false);
  const [rulesSaveResult, setRulesSaveResult] = useState<ActionResult | null>(null);
  const rulesSaveOpRef = useRef(createSaveOperationTracker());

  /** Why the item being opened could not be read; the sheet shows it instead of loading for ever. */
  const [itemLoadError, setItemLoadError] = useState<string | null>(null);

  const [librarySourceType, setLibrarySourceType] = useState<LibrarySourceType>("rules");

  const [agentSources, setAgentSources] = useState<AgentMetadataResponse[]>([]);
  const [activeAgentId, setActiveAgentId] = useState<string | null>(null);
  const [activeAgentContent, setActiveAgentContent] = useState<AgentSourceContent | null>(null);
  const activeAgentIdRef = useRef<string | null>(null);

  const [configTemplateContent, setConfigTemplateContent] = useState<DocumentContent | null>(null);
  const [activeConfigTargetId, setActiveConfigTargetId] = useState<string>("");
  const [configEditorSources, setConfigEditorSources] = useState<ConfigEditorSourceMeta[]>([]);
  const [activeConfigSourceType, setActiveConfigSourceType] = useState<string>("base");
  const [configEditorSourceContent, setConfigEditorSourceContent] = useState<DocumentContent | null>(null);
  const activeConfigSourceTypeRef = useRef(activeConfigSourceType);
  const configSourceLoadSeqRef = useRef(0);
  const docSaveOpRef = useRef(createSaveOperationTracker());
  // Bumped when a workspace switch reloads the Library, so the config source effects refetch for the new workspace.
  const [libraryReloadEpoch, setLibraryReloadEpoch] = useState(0);

  // A doc opens with nothing unsaved. Another doc starts a new draft; the same doc read again (after an edit made
  // elsewhere) refreshes the draft too, unless the user has unsaved edits, which a read never takes away.
  const draftDocIdRef = useRef<string | null>(null);
  useEffect(() => {
    const id = activeDoc?.id ?? null;
    const another = draftDocIdRef.current !== id;
    draftDocIdRef.current = id;
    if (!another && docDirtyRef.current) return;
    setDocDraft(activeDoc?.content ?? "");
    setDocDirty(false);
    if (another) setDocSaveResult(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeDoc]);

  // The same for a skill: the draft belongs to the skill that is open and follows each finished read while clean.
  const draftSkillIdRef = useRef<string | null>(null);
  useEffect(() => {
    const id = activeSkillContent?.id ?? null;
    const another = draftSkillIdRef.current !== id;
    draftSkillIdRef.current = id;
    if (!another && skillDirtyRef.current) return;
    setSkillDraft(activeSkillContent?.content ?? "");
    setSkillDirty(false);
    if (another) setSkillSaveResult(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeSkillContent]);

  useEffect(() => {
    activeConfigSourceTypeRef.current = activeConfigSourceType;
  }, [activeConfigSourceType]);

  const [packDraft, setDraft] = useState<PackDraft | null>(null);
  const draftRef = useRef<PackDraft | null>(null);
  const [savingPack, setSavingPack] = useState(false);
  const savingPackRef = useRef(false);
  const setPackDraft = useCallback((draft: PackDraft | null) => {
    draftRef.current = draft;
    setDraft(draft);
  }, []);
  const libraryDirty = isLibraryDirty(docDirty, rulesDirty, skillDirty) || packDraft !== null;

  /**
   * The user confirmed leaving with unsaved changes: both drafts go back to what is saved, so nothing stays marked
   * as unsaved (the sidebar's Library dot) and nothing comes back when the Library is opened again.
   */
  const discardDrafts = useCallback(() => {
    setDocDraft(activeDoc?.content ?? "");
    setDocDirty(false);
    setDocSaveResult(null);
    setRulesDraft(activeRulesFile?.refinements ?? "");
    setRulesDirty(false);
    setRulesSaveResult(null);
    setSkillDraft(activeSkillContent?.content ?? "");
    setSkillDirty(false);
    setSkillSaveResult(null);
  }, [activeDoc, activeRulesFile, activeSkillContent, setDocDirty, setRulesDirty, setSkillDirty]);

  // Set below, once the saves exist: "Save and continue" writes the draft that is unsaved.
  const saveDirtyDraftRef = useRef<() => Promise<boolean>>(async () => true);

  /**
   * The one leave guard of the Library, for everything that would drop the open draft (another item, another topic,
   * closing the sheet, leaving the page). With nothing unsaved it says yes at once. Otherwise it asks:
   * Discard drops the draft, Save and continue writes it first, Keep editing stays. Resolves true when the caller may
   * go on, and the draft is then already settled (text typed while Save and continue ran keeps the caller here). `confirmLabel` words the save answer for the way out ("Save and quit").
   */
  const confirmLeave = useCallback(async (confirmLabel = "Save and continue"): Promise<boolean> => {
    if (savingPackRef.current) return false;
    if (draftRef.current) {
      if (!(await confirm({
        title: "Discard this skill selection?",
        message: "Your pack choices have not been saved. Keep editing to review them first.",
        confirmLabel: "Discard selection",
        cancelLabel: "Keep editing",
        destructive: true,
      }))) return false;
      setPackDraft(null);
    }
    if (!docDirtyRef.current && !rulesDirtyRef.current && !skillDirtyRef.current) return true;
    const name = docDirtyRef.current ? activeDoc?.title : rulesDirtyRef.current ? activeRulesFile?.label : activeSkillContent?.title;
    const choice = await choose({
      title: "Unsaved changes",
      message: `${name ?? "This item"} has changes you have not saved.`,
      alternateLabel: "Discard",
      cancelLabel: "Keep editing",
      confirmLabel,
    });
    if (choice === "cancel") return false;
    if (choice === "alternate") {
      discardDrafts();
      return true;
    }
    const saved = await saveDirtyDraftRef.current();
    if (!saved) {
      // The caller stays where it is, with the editor in view: make sure it says why nothing was written.
      const failed: ActionResult = { success: false, action: "save", stdout: "", stderr: "could not be saved: your changes are still here", exit_code: null };
      if (docDirtyRef.current) setDocSaveResult(result => (result && !result.success ? result : failed));
      else if (rulesDirtyRef.current) setRulesSaveResult(result => (result && !result.success ? result : failed));
      else if (skillDirtyRef.current) setSkillSaveResult(result => (result && !result.success ? result : failed));
    }
    // Text typed while the save ran is still unsaved: leaving now would drop it, so the caller stays and may ask again.
    if (saved && (docDirtyRef.current || rulesDirtyRef.current || skillDirtyRef.current)) return false;
    return saved;
  }, [activeDoc?.title, activeRulesFile?.label, activeSkillContent?.title, choose, discardDrafts, confirm, setPackDraft]);

  const setGuardedLibrarySourceType = useCallback(async (type: LibrarySourceType) => {
    if (type === librarySourceType) return;
    if (!(await confirmLeave())) return;
    setLibrarySourceType(type);
  }, [librarySourceType, confirmLeave]);

  const skillsLoadSeqRef = useRef(0);
  const loadSkills = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    if (!isWorkspaceLoadCurrent(generation)) return;
    const sequence = ++skillsLoadSeqRef.current;
    const isCurrent = () => sequence === skillsLoadSeqRef.current && isWorkspaceLoadCurrent(generation);
    try {
      const bundled = await invoke<SkillSummary[]>("list_skills");
      if (!isCurrent()) return;
      // The skills of the user's packs follow the bundled ones. A pack problem never hides the bundle.
      let packs: PackLibrary | null = null;
      let packFailure: string | null = null;
      try {
        packs = await invoke<PackLibrary>("list_pack_skills");
      } catch (e) {
        packFailure = String(e);
      }
      if (!isCurrent()) return;
      // Without the choices the skills are listed as they are, with nothing to disable or enable.
      let choices: SkillChoices | null = null;
      try {
        choices = await invoke<SkillChoices>("list_skill_choices");
      } catch {
        choices = null;
      }
      if (!isCurrent()) return;
      const loaded = [...bundled, ...packSkillSummaries(packs)];
      setPackLibrary(packs);
      setPackError(packFailure);
      setSkillChoices(choices);
      setSkills(loaded);
      setSkillsLoaded(true);
      // A list that lacks the open skill (its pack failed to list) never takes an unsaved draft away.
      const openId = activeSkillIdRef.current;
      if (skillDirtyRef.current && openId && !loaded.some(s => s.id === openId)) return;
      if (loaded.length > 0) {
        const persistedId = activeSkillIdRef.current;
        const stillExists = persistedId && loaded.some(s => s.id === persistedId);
        const alreadyLoaded = persistedId && activeSkillContentIdRef.current === persistedId;
        if (stillExists && persistedId) {
          setActiveSkillId(persistedId);
          if (!alreadyLoaded) {
            const content = await invoke<DocumentContent>("read_skill", { id: persistedId });
            if (!isCurrent()) return;
            if (activeSkillIdRef.current !== persistedId) return;
            activeSkillContentIdRef.current = persistedId;
            setActiveSkillContent(content);
          }
        } else {
          const first = loaded[0];
          activeSkillIdRef.current = first.id;
          setActiveSkillId(first.id);
          const content = await invoke<DocumentContent>("read_skill", { id: first.id });
          if (!isCurrent()) return;
          if (activeSkillIdRef.current !== first.id) return;
          activeSkillContentIdRef.current = first.id;
          setActiveSkillContent(content);
        }
      } else {
        activeSkillIdRef.current = null;
        activeSkillContentIdRef.current = null;
        setActiveSkillId(null);
        setActiveSkillContent(null);
      }
    } catch (e) {
      if (!isCurrent()) return;
      // A failed refresh reports the error but keeps the open skill while it has an unsaved draft.
      if (!skillDirtyRef.current) {
        setSkills([]);
        setSkillsLoaded(true);
        activeSkillIdRef.current = null;
        activeSkillContentIdRef.current = null;
        setActiveSkillId(null);
        setActiveSkillContent(null);
      }
      if (!isInvalidWorkspaceError(e)) setError(`Skills: ${e}`);
    }
  }, [isInvalidWorkspaceError, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const loadDocs = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    try {
      const list = await invoke<DocSummary[]>("list_docs");
      if (!isWorkspaceLoadCurrent(generation)) return;
      setDocs(list);
      // A list that lacks the open doc never takes an unsaved draft away.
      const openId = activeDocIdRef.current;
      if (docDirtyRef.current && openId && !list.some(d => d.id === openId)) return;
      if (list.length === 0) {
        activeDocIdRef.current = null;
        setActiveDoc(null);
      } else {
        const persistedId = activeDocIdRef.current;
        if (persistedId && list.some(d => d.id === persistedId)) {
          const doc = await invoke<DocumentContent>("read_doc", { id: persistedId });
          if (!isWorkspaceLoadCurrent(generation)) return;
          if (activeDocIdRef.current !== persistedId) return;
          setActiveDoc(doc);
        } else {
          const first = list[0];
          activeDocIdRef.current = first.id;
          const doc = await invoke<DocumentContent>("read_doc", { id: first.id });
          if (!isWorkspaceLoadCurrent(generation)) return;
          if (activeDocIdRef.current !== first.id) return;
          setActiveDoc(doc);
        }
      }
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      // A failed refresh reports the error but keeps the open doc while it has an unsaved draft.
      if (!docDirtyRef.current) {
        setDocs([]);
        setActiveDoc(null);
      }
      if (!isInvalidWorkspaceError(e)) setError(`Docs: ${e}`);
    }
  }, [isInvalidWorkspaceError, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const loadAgentSources = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    try {
      const list = await invoke<AgentMetadataListResponse>("list_agent_metadata");
      if (!isWorkspaceLoadCurrent(generation)) return;
      setAgentSources(list.agents);
      if (list.agents.length > 0) {
        const persistedId = activeAgentIdRef.current;
        const stillExists = persistedId && list.agents.some(a => a.id === persistedId && a.exists);
        const firstExisting = list.agents.find(a => a.exists);
        if (stillExists && persistedId) {
          setActiveAgentId(persistedId);
          const content = await invoke<AgentSourceContent>("read_agent_source", { filename: persistedId });
          if (!isWorkspaceLoadCurrent(generation)) return;
          if (activeAgentIdRef.current !== persistedId) return;
          setActiveAgentContent(content);
        } else if (firstExisting) {
          activeAgentIdRef.current = firstExisting.id;
          setActiveAgentId(firstExisting.id);
          const content = await invoke<AgentSourceContent>("read_agent_source", { filename: firstExisting.id });
          if (!isWorkspaceLoadCurrent(generation)) return;
          if (activeAgentIdRef.current !== firstExisting.id) return;
          setActiveAgentContent(content);
        } else {
          activeAgentIdRef.current = null;
          setActiveAgentId(null);
          setActiveAgentContent(null);
        }
      } else {
        activeAgentIdRef.current = null;
        setActiveAgentId(null);
        setActiveAgentContent(null);
      }
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      setAgentSources([]);
      setActiveAgentId(null);
      setActiveAgentContent(null);
      if (!isInvalidWorkspaceError(e)) setError(`Agents: ${e}`);
    }
  }, [isInvalidWorkspaceError, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const loadAgentTemplate = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    try {
      const template = await invoke<DocumentContent>("read_agent_template");
      if (!isWorkspaceLoadCurrent(generation)) return;
      setAgentTemplate(template);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      setError(`Template: ${e}`);
    }
  }, [isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  /**
   * Lists the packs again after a change to them, and says so: the install status no longer matches them. Reads the base
   * template again when it is loaded: it carries the packs' routing lines and leaves out those naming a disabled skill.
   */
  const reloadChangedPacks = useCallback(async () => {
    onPacksChanged?.();
    await Promise.all([loadSkills(), agentTemplate ? loadAgentTemplate() : null]);
  }, [agentTemplate, loadAgentTemplate, loadSkills, onPacksChanged]);

  const reviewPackSelection = useCallback(async () => {
    const draft = draftRef.current;
    if (!draft || savingPackRef.current) return false;
    const generation = workspaceLoadGenerationRef.current;
    const summary = [
      draft.enable.length ? `Enable ${draft.enable.join(", ")}.` : "",
      draft.disable.length ? `Disable ${draft.disable.join(", ")}.` : "",
      "Saving changes your selection. Next, review the file changes before applying. Cancelling that review keeps the saved selection.",
    ].filter(Boolean).join(" ");
    if (!(await confirm({ title: "Save this skill selection?", message: summary, confirmLabel: "Save and preview", cancelLabel: "Keep editing" }))) return false;
    if (draftRef.current !== draft || !isWorkspaceLoadCurrent(generation)) return false;
    savingPackRef.current = true;
    setSavingPack(true);
    try {
      await invoke("set_bundled_selection", { ...draft });
      if (!isWorkspaceLoadCurrent(generation)) return false;
      setPackDraft(null);
      await reloadChangedPacks();
      return isWorkspaceLoadCurrent(generation);
    } catch (e) {
      if (isWorkspaceLoadCurrent(generation)) {
        setError(`Save skill selection: ${e}`);
        await loadSkills();
      }
      return false;
    } finally {
      savingPackRef.current = false;
      setSavingPack(false);
    }
  }, [confirm, isWorkspaceLoadCurrent, loadSkills, reloadChangedPacks, setError, setPackDraft, workspaceLoadGenerationRef]);

  /** Shows one rules file: its refinements become the draft, with nothing unsaved. */
  const applyRulesFile = useCallback((file: RulesFileContent, savedDraft?: string) => {
    setActiveRulesFile(file);
    if (savedDraft !== undefined && rulesDraftRef.current !== savedDraft) {
      // The user kept typing while the save ran: the newer text stays, unsaved unless it already is the saved text.
      setRulesDirty(rulesDraftRef.current !== file.refinements);
    } else {
      setRulesDraft(file.refinements);
      setRulesDirty(false);
    }
    // The list row follows what the file holds now (its refinement count, its state), never its text.
    const { layout, conflict, malformed, refinement_lines, editable, reason } = file;
    setRulesFiles(list =>
      list.map(row =>
        row.surface === file.surface ? { ...row, layout, conflict, malformed, refinement_lines, editable, reason } : row,
      ),
    );
  }, []);

  const clearActiveRulesFile = useCallback(() => {
    rulesSaveOpRef.current.invalidate();
    activeRulesSurfaceRef.current = null;
    setActiveRulesSurface(null);
    setActiveRulesFile(null);
    setRulesDraft("");
    setRulesDirty(false);
    setRulesSaveResult(null);
  }, []);

  const loadRulesFiles = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    try {
      const list = await invoke<RulesFileSummary[]>("list_rules_files");
      if (!isWorkspaceLoadCurrent(generation)) return;
      setRulesFiles(list);
      const surface = activeRulesSurfaceRef.current;
      if (surface === null) return;
      // Its harness or rules target was switched off: back to the bundled base.
      if (!list.some(file => file.surface === surface)) {
        if (!rulesDirtyRef.current) clearActiveRulesFile();
        return;
      }
      // Unsaved refinements keep the revision they were opened with, so a save still notices an outside change.
      if (rulesDirtyRef.current) return;
      const file = await invoke<RulesFileContent>("read_rules_file", { surface });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeRulesSurfaceRef.current !== surface || rulesDirtyRef.current) return;
      applyRulesFile(file);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      setRulesFiles([]);
      if (!isInvalidWorkspaceError(e)) setError(`Rules files: ${e}`);
    }
  }, [applyRulesFile, clearActiveRulesFile, isInvalidWorkspaceError, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  /** Reads the comment policy. A failure leaves it unread: Rules then shows no choice, and nothing is reported. */
  const loadCommentPolicy = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const loadSeq = ++commentPolicyLoadSeqRef.current;
    let choice: CommentPolicyChoice | null = null;
    try {
      choice = await invoke<CommentPolicyChoice>("get_comment_policy");
    } catch {
      choice = null;
    }
    if (!isWorkspaceLoadCurrent(generation) || commentPolicyLoadSeqRef.current !== loadSeq) return;
    setCommentPolicyState(choice);
  }, [isWorkspaceLoadCurrent, workspaceLoadGenerationRef]);

  /** Reads the answer style. A failure leaves it unread: Rules then shows no choice, and nothing is reported. */
  const loadAnswerStyle = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const loadSeq = ++answerStyleLoadSeqRef.current;
    let choice: AnswerStyleChoice | null = null;
    try {
      choice = await invoke<AnswerStyleChoice>("get_answer_style");
    } catch {
      choice = null;
    }
    if (!isWorkspaceLoadCurrent(generation) || answerStyleLoadSeqRef.current !== loadSeq) return;
    setAnswerStyleState(choice);
  }, [isWorkspaceLoadCurrent, workspaceLoadGenerationRef]);

  /** Reads the decision style. A failure leaves it unread: Rules then shows no choice, and nothing is reported. */
  const loadDecisionStyle = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const loadSeq = ++decisionStyleLoadSeqRef.current;
    let choice: DecisionStyleChoice | null = null;
    try {
      choice = await invoke<DecisionStyleChoice>("get_decision_style");
    } catch {
      choice = null;
    }
    if (!isWorkspaceLoadCurrent(generation) || decisionStyleLoadSeqRef.current !== loadSeq) return;
    setDecisionStyleState(choice);
  }, [isWorkspaceLoadCurrent, workspaceLoadGenerationRef]);

  /** Reads the own-rules choice. A failure leaves it unread: Rules then shows no choice, and nothing is reported. */
  const loadOwnRules = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    const loadSeq = ++ownRulesLoadSeqRef.current;
    let choice: OwnRulesChoice | null = null;
    try {
      choice = await invoke<OwnRulesChoice>("get_own_rules");
    } catch {
      choice = null;
    }
    if (!isWorkspaceLoadCurrent(generation) || ownRulesLoadSeqRef.current !== loadSeq) return;
    setOwnRulesState(choice);
  }, [isWorkspaceLoadCurrent, workspaceLoadGenerationRef]);

  const loadWorkspaceLibraryResources = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    await Promise.all([
      loadSkills(generation).catch(() => {}),
      loadDocs(generation).catch(() => {}),
      loadAgentSources(generation).catch(() => {}),
      loadAgentTemplate(generation),
      loadRulesFiles(generation),
      loadCommentPolicy(generation),
      loadAnswerStyle(generation),
      loadDecisionStyle(generation),
      loadOwnRules(generation),
    ]);
    setLibraryReloadEpoch(epoch => epoch + 1);
  }, [loadAgentSources, loadAgentTemplate, loadAnswerStyle, loadCommentPolicy, loadDecisionStyle, loadDocs, loadOwnRules, loadRulesFiles, loadSkills, workspaceLoadGenerationRef]);

  const loadLibraryView = useCallback(() => {
    void loadDocs();
    void loadSkills();
    void loadAgentSources();
    void loadAgentTemplate();
    void loadRulesFiles();
    void loadCommentPolicy();
    void loadAnswerStyle();
    void loadDecisionStyle();
    void loadOwnRules();
  }, [loadAgentSources, loadAgentTemplate, loadAnswerStyle, loadCommentPolicy, loadDecisionStyle, loadDocs, loadOwnRules, loadRulesFiles, loadSkills]);

  const resetLibraryState = useCallback(() => {
    skillsLoadSeqRef.current += 1;
    setPackDraft(null);
    setSkillChoices(null);
    setPackLibrary(null);
    setPackError(null);
    docSaveOpRef.current.invalidate();
    clearActiveRulesFile();
    setRulesFiles([]);
    setSkills([]);
    setSkillsLoaded(false);
    activeSkillIdRef.current = null;
    activeSkillContentIdRef.current = null;
    setActiveSkillId(null);
    setActiveSkillContent(null);

    activeDocIdRef.current = null;
    setDocs([]);
    setActiveDoc(null);

    activeAgentIdRef.current = null;
    setAgentSources([]);
    setActiveAgentId(null);
    setActiveAgentContent(null);
    setAgentTemplate(null);
    commentPolicyLoadSeqRef.current += 1;
    setCommentPolicyState(null);
    answerStyleLoadSeqRef.current += 1;
    setAnswerStyleState(null);
    decisionStyleLoadSeqRef.current += 1;
    setDecisionStyleState(null);
    ownRulesLoadSeqRef.current += 1;
    setOwnRulesState(null);

    // A config source load still running belongs to the old workspace.
    configSourceLoadSeqRef.current += 1;
    setConfigTemplateContent(null);
    setConfigEditorSources([]);
    setConfigEditorSourceContent(null);
  }, [clearActiveRulesFile, setPackDraft]);

  /** Opens a rules file (or, with null, the bundled base row); asks first when it would drop unsaved refinements. */
  const selectRulesFile = useCallback(async (surface: RulesSurfaceId | null) => {
    const current = activeRulesSurfaceRef.current;
    if (surface === current && rulesDirtyRef.current) return;
    if (surface !== current && !(await confirmLeave())) return;
    clearActiveRulesFile();
    if (surface === null) return;
    activeRulesSurfaceRef.current = surface;
    setActiveRulesSurface(surface);
    setItemLoadError(null);
    const generation = workspaceLoadGenerationRef.current;
    try {
      const file = await invoke<RulesFileContent>("read_rules_file", { surface });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeRulesSurfaceRef.current !== surface) return;
      applyRulesFile(file);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeRulesSurfaceRef.current !== surface) return;
      setError(`Read rules file: ${e}`);
      setItemLoadError(`Read rules file: ${e}`);
    }
  }, [applyRulesFile, clearActiveRulesFile, confirmLeave, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const openRulesFile = useCallback(
    (surface: RulesSurfaceId) => invokeOpen("open_rules_file", { surface }, "Open rules file", setError),
    [setError],
  );

  const onChangeRulesDraft = useCallback((value: string) => {
    setRulesDraft(value);
    setRulesDirty(value !== (activeRulesFile?.refinements ?? ""));
  }, [activeRulesFile, setRulesDirty]);

  const onResetRules = useCallback(() => {
    if (!activeRulesFile) return;
    setRulesDraft(activeRulesFile.refinements);
    setRulesDirty(false);
    setRulesSaveResult(null);
  }, [activeRulesFile, setRulesDirty]);

  const onSaveRules = useCallback(async (): Promise<boolean> => {
    // Only the refinements of a file the backend called editable are sent; it checks everything again.
    const file = activeRulesFile;
    if (!file || !file.editable || file.conflict !== null || file.revision === null) return false;
    const saveOpId = rulesSaveOpRef.current.capture();
    const surface = file.surface;
    const sentDraft = rulesDraft;
    const generation = workspaceLoadGenerationRef.current;
    const isCurrent = () =>
      rulesSaveOpRef.current.isCurrent(saveOpId) &&
      isWorkspaceLoadCurrent(generation) &&
      activeRulesSurfaceRef.current === surface;
    const failed = (stderr: string): ActionResult => ({
      success: false,
      action: "save_rules_refinements",
      stdout: "",
      stderr,
      exit_code: null,
    });
    setRulesSaving(true);
    setRulesSaveResult(null);
    try {
      const result = await invoke<ActionResult>("save_rules_refinements", {
        surface,
        content: rulesDraft,
        expectedRevision: file.revision,
      });
      if (!isCurrent()) return false;
      setRulesSaveResult(result);
      if (!result.success) return false;
      if (result.stdout === "unchanged") {
        setRulesDirty(rulesDraftRef.current !== sentDraft);
        return true;
      }
      const updated = await invoke<RulesFileContent>("read_rules_file", { surface });
      if (!isCurrent()) return false;
      applyRulesFile(updated, sentDraft);
      return true;
    } catch (e) {
      if (!isCurrent()) return false;
      const message = String(e);
      if (!message.includes(RULES_CHANGED_ON_DISK)) {
        setRulesSaveResult(failed(message));
        return false;
      }
      // The file changed elsewhere: show it as it is now and keep the draft, which a second save then writes.
      try {
        const updated = await invoke<RulesFileContent>("read_rules_file", { surface });
        if (!isCurrent()) return false;
        setActiveRulesFile(updated);
        setRulesSaveResult(failed("changed on disk: reloaded, save again to overwrite"));
      } catch (reloadError) {
        if (!isCurrent()) return false;
        setRulesSaveResult(failed(String(reloadError)));
      }
      return false;
    } finally {
      setRulesSaving(false);
    }
  }, [activeRulesFile, applyRulesFile, isWorkspaceLoadCurrent, rulesDraft, setRulesDirty, workspaceLoadGenerationRef]);

  const selectDoc = useCallback(async (id: string) => {
    if (id !== activeDoc?.id && !(await confirmLeave())) return;
    docSaveOpRef.current.invalidate();
    activeDocIdRef.current = id;
    setItemLoadError(null);
    const generation = workspaceLoadGenerationRef.current;
    try {
      const doc = await invoke<DocumentContent>("read_doc", { id });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeDocIdRef.current !== id) return;
      setActiveDoc(doc);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeDocIdRef.current !== id) return;
      setError(`Read doc: ${e}`);
      setItemLoadError(`Read doc: ${e}`);
    }
  }, [activeDoc?.id, confirmLeave, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const openDocEditor = useCallback(
    (id: string) => invokeOpen("open_doc", { id }, "Open doc", setError),
    [setError],
  );

  const onSaveDoc = useCallback(async (): Promise<boolean> => {
    // Only personal docs are saved; the backend refuses bundled ids too.
    if (!activeDoc || !isPersonalDoc(activeDoc)) return false;
    const saveOpId = docSaveOpRef.current.capture();
    const docId = activeDoc.id;
    const sentDraft = docDraft;
    const generation = workspaceLoadGenerationRef.current;
    setDocSaving(true);
    setDocSaveResult(null);
    try {
      const result = await invoke<ActionResult>("save_doc", {
        id: docId,
        content: docDraft,
        expectedRevision: activeDoc.revision,
      });
      if (!docSaveOpRef.current.isCurrent(saveOpId)) return false;
      if (!isWorkspaceLoadCurrent(generation)) return false;
      if (activeDocIdRef.current !== docId) return false;
      setDocSaveResult(result);
      if (result.success) {
        if (result.stdout !== "unchanged") {
          const updated = await invoke<DocumentContent>("read_doc", { id: docId });
          if (!docSaveOpRef.current.isCurrent(saveOpId)) return false;
          if (!isWorkspaceLoadCurrent(generation)) return false;
          if (activeDocIdRef.current !== docId) return false;
          setActiveDoc(updated);
          // Text typed while the save ran stays, unsaved; otherwise the draft is the text the backend has now.
          if (docDraftRef.current === sentDraft) {
            setDocDraft(updated.content);
            setDocDirty(false);
          } else {
            setDocDirty(docDraftRef.current !== updated.content);
          }
        } else {
          setDocDirty(docDraftRef.current !== sentDraft);
        }
      }
      return result.success;
    } catch (e) {
      const isCurrent = () =>
        docSaveOpRef.current.isCurrent(saveOpId) &&
        isWorkspaceLoadCurrent(generation) &&
        activeDocIdRef.current === docId;
      const failed = (stderr: string) =>
        setDocSaveResult({ success: false, action: "save_doc", stdout: "", stderr, exit_code: null });
      if (!isCurrent()) return false;
      const message = String(e);
      if (!message.includes(RULES_CHANGED_ON_DISK)) {
        failed(message);
        return false;
      }
      // Changed elsewhere, as for rules: show the file as it is now and keep the draft, which a second save writes.
      try {
        const updated = await invoke<DocumentContent>("read_doc", { id: docId });
        if (!isCurrent()) return false;
        setActiveDoc(updated);
        failed("changed on disk: reloaded, save again to overwrite");
      } catch (reloadError) {
        if (isCurrent()) failed(String(reloadError));
      }
      return false;
    } finally {
      setDocSaving(false);
    }
  }, [activeDoc, docDraft, isWorkspaceLoadCurrent, setDocDirty, workspaceLoadGenerationRef]);

  const onResetDoc = useCallback(() => {
    if (activeDoc) {
      setDocDraft(activeDoc.content);
      setDocDirty(false);
      setDocSaveResult(null);
    }
  }, [activeDoc, setDocDirty]);

  const onChangeDocDraft = useCallback((value: string) => {
    setDocDraft(value);
    setDocDirty(value !== (activeDoc?.content ?? ""));
  }, [activeDoc, setDocDirty]);

  /** Creates the doc from the title and slug; resolves with its id (it is then the open doc), or null when it was not created. */
  const onCreateDoc = useCallback(async (): Promise<string | null> => {
    if (!(await confirmLeave())) return null;
    const title = createDocTitle.trim();
    const slug = createDocSlug.trim();
    if (!title || !slug) {
      setCreateDocError("Title and slug are required");
      return null;
    }
    setCreateDocCreating(true);
    setCreateDocError(null);
    try {
      const doc = await invoke<DocumentContent>("create_doc", { title, slug, content: null });
      setShowCreateDoc(false);
      setCreateDocTitle("");
      setCreateDocSlug("");
      activeDocIdRef.current = doc.id;
      setActiveDoc(doc);
      await loadDocs();
      return doc.id;
    } catch (e) {
      setCreateDocError(String(e));
      return null;
    } finally {
      setCreateDocCreating(false);
    }
  }, [createDocSlug, createDocTitle, confirmLeave, loadDocs]);

  const selectAgent = useCallback(async (id: string) => {
    activeAgentIdRef.current = id;
    setActiveAgentId(id);
    setItemLoadError(null);
    const generation = workspaceLoadGenerationRef.current;
    try {
      const content = await invoke<AgentSourceContent>("read_agent_source", { filename: id });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeAgentIdRef.current !== id) return;
      setActiveAgentContent(content);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeAgentIdRef.current !== id) return;
      setError(`Read agent: ${e}`);
      setItemLoadError(`Read agent: ${e}`);
    }
  }, [isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const loadConfigTemplate = useCallback(async (targetId: string, generation = workspaceLoadGenerationRef.current) => {
    if (targetId === "opencode_config") return;
    const loadSeq = ++configSourceLoadSeqRef.current;
    try {
      const content = await invoke<DocumentContent>("read_config_template", { targetId });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (configSourceLoadSeqRef.current !== loadSeq) return;
      if (activeConfigTargetId !== targetId) return;
      setConfigTemplateContent(content);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (configSourceLoadSeqRef.current !== loadSeq) return;
      setError(`Config: ${e}`);
      setItemLoadError(`Config: ${e}`);
    }
  }, [activeConfigTargetId, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const loadConfigEditorSources = useCallback(async (generation = workspaceLoadGenerationRef.current) => {
    try {
      const sources = await invoke<ConfigEditorSourceMeta[]>("list_opencode_config_editor_sources");
      if (!isWorkspaceLoadCurrent(generation)) return;
      setConfigEditorSources(sources);
    } catch {
      // non-critical
    }
  }, [isWorkspaceLoadCurrent, workspaceLoadGenerationRef]);

  const loadConfigEditorSourceContent = useCallback(async (sourceType: string, generation = workspaceLoadGenerationRef.current) => {
    const loadSeq = ++configSourceLoadSeqRef.current;
    activeConfigSourceTypeRef.current = sourceType;
    try {
      const content = await invoke<DocumentContent>("read_opencode_config_source", { sourceType });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (configSourceLoadSeqRef.current !== loadSeq) return;
      if (activeConfigSourceTypeRef.current !== sourceType) return;
      if (activeConfigTargetId !== "opencode_config") return;
      setConfigEditorSourceContent(content);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (configSourceLoadSeqRef.current !== loadSeq) return;
      setError(`Config source: ${e}`);
      setItemLoadError(`Config source: ${e}`);
    }
  }, [activeConfigTargetId, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const selectConfigTarget = useCallback((targetId: string) => {
    setItemLoadError(null);
    setActiveConfigTargetId(targetId);
    setActiveConfigSourceType("base");
    setConfigEditorSourceContent(null);
  }, []);

  const selectConfigSourceType = useCallback((sourceType: string) => {
    setItemLoadError(null);
    setActiveConfigSourceType(sourceType);
    setConfigEditorSourceContent(null);
  }, []);

  /** Stops holding the installed skills of a pack that is gone; the next Install removes them (with a backup). Resolves true once it is forgotten. */
  const forgetPack = useCallback(async (name: string): Promise<boolean> => {
    const ok = await confirm({
      title: `Forget pack ${name}?`,
      message: `The skills installed from ${name} are no longer kept. The next Install removes the copies Riggverk installed, with a backup. Your own files in the pack folder are not touched.`,
      confirmLabel: "Forget pack",
      destructive: true,
    });
    if (!ok) return false;
    try {
      await invoke<number>("forget_pack", { name });
      await reloadChangedPacks();
      return true;
    } catch (e) {
      setError(`Forget pack: ${e}`);
      return false;
    }
  }, [confirm, reloadChangedPacks, setError]);

  /**
   * Uses the skill `name` of `pack` in place of the bundled skill of that name (asking first), or the bundled skill
   * again (`pack` null). Only the choice is saved: the next Update shows and makes the change. Resolves true once saved.
   */
  const preferPackSkill = useCallback(async (name: string, pack: string | null): Promise<boolean> => {
    if (pack !== null) {
      const ok = await confirm({
        title: `Use your ${name} from ${pack}?`,
        message: `The next Update installs ${name} from the pack ${pack} in place of the bundled ${name}, in every agent, with a backup; z restores it. The bundled ${name} is not installed while this choice stands, and a disabled ${name} is enabled. Use bundled goes back.`,
        confirmLabel: "Use mine",
      });
      if (!ok) return false;
    }
    try {
      await invoke("prefer_pack_skill", { name, pack });
      await reloadChangedPacks();
      return true;
    } catch (e) {
      setError(`${pack !== null ? "Use mine" : "Use bundled"}: ${e}`);
      return false;
    }
  }, [confirm, reloadChangedPacks, setError]);

  /**
   * Disables (asking first: the next Update removes the installed copies) or enables skills for every harness, then
   * lists the skills again, and reads the base template again when it is loaded: its routing lines that name the skills
   * leave or come back. Resolves true once the choice is saved.
   */
  const setSkillsEnabled = useCallback(async (names: string[], enabled: boolean): Promise<boolean> => {
    if (!names.length || savingPackRef.current || draftRef.current) return false;
    const generation = workspaceLoadGenerationRef.current;
    if (!enabled) {
      const list = names.join(", ");
      const one = names.length === 1;
      // Own properties only: a skill may be named like an inherited member ("constructor").
      const referrers = skillChoices?.named_by;
      const disabled = new Set(skillChoices?.disabled.map(entry => entry.name) ?? []);
      const namedBy = [...new Set(names.flatMap(name => (referrers && Object.prototype.hasOwnProperty.call(referrers, name) ? referrers[name] ?? [] : [])))]
        .filter(name => !names.includes(name) && !disabled.has(name))
        .sort();
      const ok = await confirm({
        title: `Disable ${list}?`,
        message: [
          `The next Update removes the ${one ? "copies" : "copies of each"} Riggverk installed in your agents, with a backup; z restores them. Routing lines that name ${one ? "it" : "them"} leave the rules block. An edited copy stays until you delete it.`,
          namedBy.length > 0 ? `Named by ${namedBy.join(", ")}; they will point to a skill that is not installed.` : "",
        ].filter(Boolean).join(" "),
        confirmLabel: "Disable",
        destructive: true,
      });
      if (!ok) return false;
    }
    if (!isWorkspaceLoadCurrent(generation) || savingPackRef.current || draftRef.current) return false;
    try {
      await invoke("set_skills_enabled", { names, enabled });
      if (!isWorkspaceLoadCurrent(generation)) return false;
      await reloadChangedPacks();
      return true;
    } catch (e) {
      if (isWorkspaceLoadCurrent(generation)) setError(`${enabled ? "Enable" : "Disable"} skill: ${e}`);
      return false;
    }
  }, [confirm, isWorkspaceLoadCurrent, reloadChangedPacks, setError, skillChoices, workspaceLoadGenerationRef]);

  /**
   * Turns every bundled skill off or on at once, except a name a pack skill of the user's stands in for (see
   * `bundledToggle`). Reads the skills, the choices and the packs again first, so it works from a page where the Library
   * has not loaded them. `ask` asks before turning them off, when the next Update would remove installed copies. Resolves
   * true once the choice is saved, and true without a write when there is nothing to change.
   */
  const setBundledEnabled = useCallback(async (enabled: boolean, ask = true): Promise<boolean> => {
    if (draftRef.current || savingPackRef.current) return false;
    const generation = workspaceLoadGenerationRef.current;
    const current = () => isWorkspaceLoadCurrent(generation) && !draftRef.current && !savingPackRef.current;
    let toggle;
    let revision: string;
    try {
      const [bundled, choices, packs] = await Promise.all([
        invoke<SkillSummary[]>("list_skills"),
        invoke<SkillChoices>("list_skill_choices"),
        invoke<PackLibrary>("list_pack_skills"),
      ]);
      if (!current()) return false;
      if (choices.problem) throw new Error(choices.problem);
      if (packs.record_problem || !choices.selection_revision) {
        throw new Error("Cannot verify personal pack choices. Reload the Library.");
      }
      revision = choices.selection_revision;
      toggle = bundledToggle(
        bundled.map(skill => skill.name),
        choices.disabled.map(entry => entry.name),
        packs,
      );
    } catch (e) {
      if (current()) setError(`${enabled ? "Enable" : "Disable"} all bundled skills: ${e instanceof Error ? e.message : e}`);
      return false;
    }
    const names = enabled ? toggle.disabled : toggle.enabled;
    if (names.length === 0) return true;
    if (!enabled && ask) {
      const ok = await confirm({
        title: names.length === 1 ? "Disable the bundled skill?" : `Disable all ${names.length} bundled skills?`,
        message: "The next Update removes the copies Riggverk installed in your agents, with a backup; z restores them. Routing lines that name them leave the rules block, and an edited copy stays until you delete it. The skills of your packs stay. Enable all brings them back.",
        confirmLabel: "Disable all",
        destructive: true,
      });
      if (!ok) return false;
    }
    if (!current()) return false;
    try {
      await invoke("set_bundled_selection", { enable: enabled ? names : [], disable: enabled ? [] : names, revision });
      if (!isWorkspaceLoadCurrent(generation)) return false;
      await reloadChangedPacks();
      return true;
    } catch (e) {
      if (current()) setError(`${enabled ? "Enable" : "Disable"} all bundled skills: ${e}`);
      return false;
    }
  }, [confirm, isWorkspaceLoadCurrent, reloadChangedPacks, setError, workspaceLoadGenerationRef]);

  /**
   * Chooses how much agents comment code, for every harness, then reads the policy and the base template (which carries
   * the section) again. The next Update changes the rules files, with a diff and undo. Resolves true once saved.
   */
  const setCommentPolicy = useCallback(async (level: CommentPolicyLevel): Promise<boolean> => {
    try {
      await invoke("set_comment_policy", { level });
    } catch (e) {
      setError(`Code comments: ${e}`);
      // The refusal may be a file that became unusable: read it again, so the Library says why and offers no level.
      await loadCommentPolicy();
      return false;
    }
    // What the next Update writes changed: the overview plans it again.
    onPacksChanged?.();
    await Promise.all([loadCommentPolicy(), loadAgentTemplate()]);
    return true;
  }, [loadAgentTemplate, loadCommentPolicy, onPacksChanged, setError]);

  /**
   * Chooses how agents word their answers, for every harness, then reads the style and the base template (which carries
   * the section) again. The next Update changes the rules files, with a diff and undo. Resolves true once saved.
   */
  const setAnswerStyle = useCallback(async (level: AnswerStyleLevel): Promise<boolean> => {
    try {
      await invoke("set_answer_style", { level });
    } catch (e) {
      setError(`Answer style: ${e}`);
      // The refusal may be a file that became unusable: read it again, so the Library says why and offers no level.
      await loadAnswerStyle();
      return false;
    }
    // What the next Update writes changed: the overview plans it again.
    onPacksChanged?.();
    await Promise.all([loadAnswerStyle(), loadAgentTemplate()]);
    return true;
  }, [loadAgentTemplate, loadAnswerStyle, onPacksChanged, setError]);

  /**
   * Chooses how agents put the user's decisions, for every harness, then reads the style and the base template (which
   * carries the section) again. The next Update changes the rules files, with a diff and undo. Resolves true once saved.
   */
  const setDecisionStyle = useCallback(async (level: DecisionStyleLevel): Promise<boolean> => {
    try {
      await invoke("set_decision_style", { level });
    } catch (e) {
      setError(`Decisions: ${e}`);
      // The refusal may be a file that became unusable: read it again, so the Library says why and offers no level.
      await loadDecisionStyle();
      return false;
    }
    // What the next Update writes changed: the overview plans it again.
    onPacksChanged?.();
    await Promise.all([loadDecisionStyle(), loadAgentTemplate()]);
    return true;
  }, [loadAgentTemplate, loadDecisionStyle, onPacksChanged, setError]);

  /**
   * Chooses the agent whose own rules every other rules file gets, or off with null, then reads the choice again. The
   * next Update changes the rules files, with a diff and undo. Resolves true once saved.
   */
  const setOwnRules = useCallback(async (source: OwnRulesSource | null): Promise<boolean> => {
    try {
      await invoke("set_own_rules", { source });
    } catch (e) {
      setError(`Your own rules: ${e}`);
      await loadOwnRules();
      return false;
    }
    onPacksChanged?.();
    await loadOwnRules();
    return true;
  }, [loadOwnRules, onPacksChanged, setError]);

  const readSkill = useCallback(async (id: string) => {
    if (id !== activeSkillIdRef.current && !(await confirmLeave())) return;
    activeSkillIdRef.current = id;
    setActiveSkillId(id);
    setItemLoadError(null);
    const generation = workspaceLoadGenerationRef.current;
    try {
      const content = await invoke<DocumentContent>("read_skill", { id });
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeSkillIdRef.current !== id) return;
      activeSkillContentIdRef.current = id;
      setActiveSkillContent(content);
    } catch (e) {
      if (!isWorkspaceLoadCurrent(generation)) return;
      if (activeSkillIdRef.current !== id) return;
      setError(`Read skill: ${e}`);
      setItemLoadError(`Read skill: ${e}`);
    }
  }, [confirmLeave, isWorkspaceLoadCurrent, setError, workspaceLoadGenerationRef]);

  const onChangeSkillDraft = useCallback((value: string) => {
    setSkillDraft(value);
    setSkillDirty(value !== (activeSkillContent?.content ?? ""));
  }, [activeSkillContent, setSkillDirty]);

  const onResetSkill = useCallback(() => {
    setSkillDraft(activeSkillContent?.content ?? "");
    setSkillDirty(false);
    setSkillSaveResult(null);
  }, [activeSkillContent, setSkillDirty]);

  /** Saves the open skill of the personal pack (the backend refuses every other id); true once it is on disk. */
  const onSaveSkill = useCallback(async (): Promise<boolean> => {
    const skill = activeSkillContent;
    if (!skill || !skill.id.startsWith(PERSONAL_SKILL_PREFIX)) return false;
    const saveOpId = skillSaveOpRef.current.capture();
    const sentDraft = skillDraft;
    const generation = workspaceLoadGenerationRef.current;
    const isCurrent = () =>
      skillSaveOpRef.current.isCurrent(saveOpId) &&
      isWorkspaceLoadCurrent(generation) &&
      activeSkillIdRef.current === skill.id;
    setSkillSaving(true);
    setSkillSaveResult(null);
    try {
      const result = await invoke<ActionResult>("save_pack_skill", {
        id: skill.id,
        content: skillDraft,
        expectedRevision: skill.revision,
      });
      if (!isCurrent()) return false;
      setSkillSaveResult(result);
      if (!result.success) return false;
      if (result.stdout !== "unchanged") {
        // A personal pack skill is installed by the next Update, like any other pack change.
        onPacksChanged?.();
        const updated = await invoke<DocumentContent>("read_skill", { id: skill.id });
        if (!isCurrent()) return false;
        activeSkillContentIdRef.current = updated.id;
        setActiveSkillContent(updated);
        if (skillDraftRef.current === sentDraft) {
          setSkillDraft(updated.content);
          setSkillDirty(false);
        } else {
          setSkillDirty(skillDraftRef.current !== updated.content);
        }
      } else {
        setSkillDirty(skillDraftRef.current !== sentDraft);
      }
      return true;
    } catch (e) {
      if (!isCurrent()) return false;
      const failed = (stderr: string) =>
        setSkillSaveResult({ success: false, action: "save_pack_skill", stdout: "", stderr, exit_code: null });
      const message = String(e);
      if (!message.includes(RULES_CHANGED_ON_DISK)) {
        failed(message);
        return false;
      }
      // Changed elsewhere, as for rules: show the file as it is now and keep the draft, which a second save writes.
      try {
        const updated = await invoke<DocumentContent>("read_skill", { id: skill.id });
        if (!isCurrent()) return false;
        activeSkillContentIdRef.current = updated.id;
        setActiveSkillContent(updated);
        failed("changed on disk: reloaded, save again to overwrite");
      } catch (reloadError) {
        if (isCurrent()) failed(String(reloadError));
      }
      return false;
    } finally {
      setSkillSaving(false);
    }
  }, [activeSkillContent, isWorkspaceLoadCurrent, onPacksChanged, setSkillDirty, skillDraft, workspaceLoadGenerationRef]);

  /**
   * Copies a bundled skill into the personal pack under `newName`, then lists the packs again so the copy shows. The
   * backend's refusal (a taken name, a refused pack) is thrown for the caller to show; nothing else changes.
   */
  const copySkillToPack = useCallback(async (name: string, newName: string): Promise<PackSkillCopy> => {
    const copy = await invoke<PackSkillCopy>("copy_skill_to_pack", { name, newName });
    await reloadChangedPacks();
    return copy;
  }, [reloadChangedPacks]);

  /** Copies what the paths hold into the backend's private staging and shows it; nothing is published. */
  const previewSkillImport = useCallback(
    (paths: string[]) => invoke<SkillImportPreview>("preview_skill_import", { paths }),
    [],
  );

  /**
   * Publishes the previewed skills into pack:imported, then lists the packs again, also after a refusal, which may
   * come after some skills are in. Refusals are thrown for the dialog.
   */
  const commitSkillImport = useCallback(async (token: string, selection: string[], renames: Record<string, string>, routing: ImportRouting) => {
    try {
      return await invoke<SkillImportResult>("commit_skill_import", { token, selection, renames, routing });
    } finally {
      await reloadChangedPacks();
    }
  }, [reloadChangedPacks]);

  /** Saves (or with null removes) an imported skill's routing line, then lists the packs again. Refusals are thrown. */
  const setImportedSkillRouting = useCallback(async (name: string, when: string | null) => {
    const message = await invoke<string>("set_imported_skill_routing", { name, when });
    await reloadChangedPacks();
    return message;
  }, [reloadChangedPacks]);

  /** Moves an imported skill into a backup once the user agrees; resolves with the notice, or null. */
  const removeImportedSkill = useCallback(async (name: string): Promise<string | null> => {
    const ok = await confirm({
      title: `Remove import ${name}?`,
      message: `${name} leaves pack:imported and goes into a backup; Undo import puts it back. The next Update removes the copies installed in your agents, with a backup.`,
      confirmLabel: "Remove import",
      destructive: true,
    });
    if (!ok) return null;
    try {
      const message = await invoke<string>("remove_imported_skill", { name });
      await reloadChangedPacks();
      return message;
    } catch (e) {
      setError(`Remove import: ${e}`);
      return null;
    }
  }, [confirm, reloadChangedPacks, setError]);

  /** Takes back the last import, replacement or removal once the user agrees; resolves with the notice, or null. */
  const undoLastImport = useCallback(async (): Promise<string | null> => {
    const undo = packLibrary?.undo_import;
    const what = !undo ? "the last import" : undo.action === "import" ? `the import of ${undo.name}` : undo.action === "replace" ? `the new import of ${undo.name}` : `the removal of ${undo.name}`;
    const ok = await confirm({
      title: "Undo import?",
      message: `This takes back ${what}. What it replaces goes into a backup first. Agents see the change at the next Update.`,
      confirmLabel: "Undo import",
    });
    if (!ok) return null;
    try {
      const message = await invoke<string>("undo_last_import");
      await reloadChangedPacks();
      return message;
    } catch (e) {
      setError(`Undo import: ${e}`);
      return null;
    }
  }, [confirm, packLibrary, reloadChangedPacks, setError]);

  // The configs load whenever the Library is open, not only on their topic: a search result can open one from any topic.
  // Choosing a target resets the source itself, so only a new visit or a workspace reload sends it back to the base.
  const configSourceVisitRef = useRef("");
  useEffect(() => {
    if (view === "library" && activeConfigTargetId) {
      configSourceLoadSeqRef.current += 1;
      setConfigTemplateContent(null);
      setConfigEditorSourceContent(null);
      // Every run notes the visit, whatever the target: a source chosen together with a switch to OpenCode's target
      // (a search result) is not a first visit and keeps its source.
      const visit = `${view}:${libraryReloadEpoch}`;
      const firstOfVisit = configSourceVisitRef.current !== visit;
      configSourceVisitRef.current = visit;
      if (activeConfigTargetId === "opencode_config") {
        void loadConfigEditorSources();
        if (firstOfVisit) setActiveConfigSourceType("base");
      } else {
        void loadConfigTemplate(activeConfigTargetId);
      }
    }
  }, [view, activeConfigTargetId, libraryReloadEpoch, loadConfigTemplate, loadConfigEditorSources]);

  useEffect(() => {
    if (activeConfigTargetId === "opencode_config" && activeConfigSourceType && view === "library") {
      void loadConfigEditorSourceContent(activeConfigSourceType);
    }
  }, [activeConfigTargetId, activeConfigSourceType, view, libraryReloadEpoch, loadConfigEditorSourceContent]);

  saveDirtyDraftRef.current = () => (docDirtyRef.current ? onSaveDoc() : rulesDirtyRef.current ? onSaveRules() : onSaveSkill());

  return {
    skills,
    skillsLoaded,
    packLibrary,
    packError,
    forgetPack,
    preferPackSkill,
    skillChoices,
    setSkillsEnabled,
    setBundledEnabled,
    packDraft,
    setPackDraft,
    savingPack,
    reviewPackSelection,
    commentPolicy,
    setCommentPolicy,
    loadCommentPolicy,
    answerStyle,
    setAnswerStyle,
    loadAnswerStyle,
    decisionStyle,
    setDecisionStyle,
    ownRules,
    setOwnRules,
    loadDecisionStyle,
    activeSkillId,
    activeSkillContent,
    readSkill,
    skillDraft,
    skillDirty,
    skillSaving,
    skillSaveResult,
    onChangeSkillDraft,
    onSaveSkill,
    onResetSkill,
    copySkillToPack,
    previewSkillImport,
    commitSkillImport,
    setImportedSkillRouting,
    removeImportedSkill,
    undoLastImport,
    docs,
    activeDoc,
    docDraft,
    docDirty,
    docSaving,
    docSaveResult,
    showCreateDoc,
    createDocTitle,
    createDocSlug,
    createDocError,
    createDocCreating,
    setShowCreateDoc,
    setCreateDocTitle,
    setCreateDocSlug,
    selectDoc,
    openDocEditor,
    onChangeDocDraft,
    onSaveDoc,
    onResetDoc,
    onCreateDoc,
    agentTemplate,
    rulesFiles,
    activeRulesSurface,
    activeRulesFile,
    rulesDraft,
    rulesDirty,
    rulesSaving,
    rulesSaveResult,
    selectRulesFile,
    openRulesFile,
    onChangeRulesDraft,
    onSaveRules,
    onResetRules,
    loadRulesFiles,
    librarySourceType,
    setGuardedLibrarySourceType,
    confirmLeave,
    discardDrafts,
    libraryDirty,
    itemLoadError,
    agentSources,
    activeAgentId,
    activeAgentContent,
    selectAgent,
    configTemplateContent,
    activeConfigTargetId,
    setActiveConfigTargetId,
    configEditorSources,
    activeConfigSourceType,
    configEditorSourceContent,
    selectConfigTarget,
    selectConfigSourceType,
    loadSkills,
    loadDocs,
    loadAgentSources,
    loadAgentTemplate,
    loadWorkspaceLibraryResources,
    loadLibraryView,
    resetLibraryState,
  };
}

export { BUNDLED_CONFIG_TARGET_IDS };
