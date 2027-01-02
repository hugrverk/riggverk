import { optionalSkills } from "../lib/builtInPacks";
/**
 * Browser-only mock of the Tauri backend for visual QA (`vite dev` + `?mock=<scenario>`).
 *
 * Loaded by main.tsx only when `import.meta.env.DEV && !isTauri()` and the URL has a
 * `mock` query parameter, so production bundles never contain it. Scenarios:
 *   default   everything installed, OpenCode + Claude have updates
 *   conflict  Claude plan with + ~ − ! rows, Cursor blocked by a conflict; rules files in every state:
 *             Claude edited block (`&rules=legacy|malformed|managed|update|current|absent` picks another state),
 *             Codex base update keeping 14 refinement lines plus the AGENTS.override.md warning,
 *             OpenCode plain file that differs from every shipped base;
 *             skills: an older app copy of `tdd` beside the current one for Codex, and two copies of the user's own `my-deploy`;
 *             skill and agent files in conflict (edited `tdd`, two files of `security-audit`, an edited Claude agent `verifier`)
 *             and kept ones (`diagnose` with a bundled update waiting, the agent `sentinel`);
 *             the Codex config is on, with `approvals_reviewer = "auto_review"` differing from Riggverk's value: the card
 *             offers "Keep mine" (`m`, which asks first) and "Use Riggverk defaults" (`preview_codex_config_defaults`, a
 *             preview with fingerprint and token, then `apply_codex_config_defaults`, which writes the template value)
 *   fresh     nothing installed, no backups, no transactions
 *   error     status/diagnostics calls fail (exercises the error line); the workspace is not valid, so the
 *             Library still lists the bundled items but no personal doc
 *   empty     valid workspace with no docs, skills or agents (the empty states of the lists; the real bundle is never empty)
 * `&theme=light|dark|system` sets the persisted appearance; `&bg=212121&fg=e6e6e8&accent=aaaaaa` (hex without `#`) set
 * saved custom colours. Copilot, Pi, Kilo, Antigravity and Grok are off until Settings
 * turns them on; `&light=unserved` leaves Copilot and Pi without a skills folder (an isolated Codex home).
 * `&pace=slow` slows the progress events of a task down, so a run can be watched.
 *
 * Mutating commands update in-memory state so install/rollback/save flows round-trip. Apply, uninstall and
 * rollback emit `apply-progress` events like the backend does (backup, then one file at a time, then done).
 */
import { emit } from "@tauri-apps/api/event";
import { mockIPC } from "@tauri-apps/api/mocks";
import { harnessForSurface, isLightAgent, isSurfaceEnabled, RETIRING_SURFACES } from "../lib/harnessInstallation";
import { ownWhen, routingLine, whenProblem } from "../views/library/routing";
import { INSTALL_AGENTS } from "../types";
import { version as APP_VERSION } from "../../package.json";
import type {
  ActionResult,
  OwnRulesChoice,
  OwnRulesSource,
  CodexConfigDefaultsPreview,
  CodexConfigKey,
  AgentMetadataListResponse,
  AgentSourceContent,
  AgentTargetMeta,
  AppSettings,
  ApplyProgress,
  BackupRunDetails,
  BackupRunSummary,
  ClaudeRuntimeHealth,
  CodexRuntimeHealth,
  ConfigEditorSourceMeta,
  CursorProfileHealth,
  DocSummary,
  DocumentContent,
  EffectiveSkillLoads,
  FileDiffView,
  FilesStatus,
  FilesSurfaceId,
  FileUnit,
  GetSettingsResponse,
  InstallAgent,
  InstallationState,
  InstallationStatus,
  LightAgent,
  LightRuntimeHealth,
  ListAvailableModelsResult,
  OpenCodeModelSelection,
  OpenCodeRuntimeHealth,
  OperationKind,
  PlannedOperation,
  RulesConversionPreview,
  RulesDiffMode,
  RulesDiffView,
  RulesFileContent,
  RulesFileSummary,
  RulesMalformedReason,
  ImportCandidate,
  ImportFlag,
  PackLibrary,
  PackWrite,
  PackSkillEntry,
  SkillImportPreview,
  SkillImportResult,
  RulesStatus,
  RulesSurfaceId,
  SecurityPosture,
  SetupHistoryEntry,
  SetupPlan,
  SetupResult,
  SetupSurfaceId,
  SkillCopy,
  SkillLoad,
  SkillChoices,
  CommentPolicyChoice,
  CommentPolicyLevel,
  AnswerStyleChoice,
  AnswerStyleLevel,
  DecisionStyleChoice,
  DecisionStyleLevel,
  SkillLoadFlag,
  SkillReadFolder,
  SkillSummary,
  SurfaceInstallationStatus,
  TakeBundledPreview,
  UninstallPlanView,
  WorkspaceDiagnostics,
} from "../types";

// `update`: like `default`, in a build with app updates on and a newer version on offer.
type Scenario = "default" | "conflict" | "fresh" | "error" | "empty" | "update";

const params = new URLSearchParams(location.search);
const scenarioParam = params.get("mock");
const scenario: Scenario = (["default", "conflict", "fresh", "error", "empty", "update"] as const).includes(
  scenarioParam as Scenario,
)
  ? (scenarioParam as Scenario)
  : "default";
const progressPace = params.get("pace") === "slow" ? 10 : 1;
const themeParam = params.get("theme");
const appearance: AppSettings["appearance"] =
  themeParam === "light" || themeParam === "dark" || themeParam === "system" ? themeParam : "dark";
const colorParam = (key: string): string | null => {
  const value = params.get(key);
  return value && /^[0-9a-fA-F]{6}$/.test(value) ? `#${value.toLowerCase()}` : null;
};

const HOME = "/Users/mock";
const WORKSPACE = `${HOME}/.config/riggverk`;
const BACKUP_ROOT = `${HOME}/Library/Application Support/se.hugrverk.riggverk/backups`;
const BUNDLE_DIGEST = "a7c3e1";
const INSTALLED_DIGEST = "91be20";

const delay = (ms: number) => new Promise(resolve => setTimeout(resolve, ms));

/* ---- settings ---- */

const TARGETS: AgentTargetMeta[] = [
  { id: "codex_rules", label: "codex rules", harness: "codex", kind: "rules", target_rel: ".codex/AGENTS.md", source_rel: "templates/sync/codex-rules.md" },
  { id: "opencode_rules", label: "opencode rules", harness: "opencode", kind: "rules", target_rel: ".config/opencode/AGENTS.md", source_rel: "templates/sync/opencode-rules.md" },
  { id: "claude_rules", label: "claude rules", harness: "claude", kind: "rules", target_rel: ".claude/CLAUDE.md", source_rel: "templates/sync/claude-rules.md" },
  { id: "opencode_agents", label: "opencode agents", harness: "opencode", kind: "agents", target_rel: ".config/opencode/agents", source_rel: "agents" },
  { id: "claude_agents", label: "claude agents", harness: "claude", kind: "agents", target_rel: ".claude/agents", source_rel: "templates/claude/agents" },
  { id: "codex_agents", label: "codex agents", harness: "codex", kind: "agents", target_rel: ".codex/agents", source_rel: "templates/codex/agents" },
  { id: "opencode_config", label: "opencode config", harness: "opencode", kind: "config", target_rel: ".config/opencode/opencode.json", source_rel: "templates/opencode.json" },
  { id: "codex_config", label: "codex config", harness: "codex", kind: "config", target_rel: ".codex/config.toml", source_rel: "templates/codex/config.toml" },
  { id: "claude_config", label: "claude config", harness: "claude", kind: "config", target_rel: ".claude/settings.json", source_rel: "" },
  { id: "claude_skill_overrides", label: "claude skill overrides", harness: "claude", kind: "config", target_rel: ".claude/settings.json", source_rel: "" },
  { id: "claude_code_mode", label: "claude code mode", harness: "claude", kind: "config", target_rel: ".claude/settings.json", source_rel: "" },
  { id: "cursor_setup", label: "grok build agents", harness: "cursor", kind: "agents", target_rel: ".cursor/agents", source_rel: "templates/cursor/agents" },
  { id: "copilot_rules", label: "copilot rules", harness: "copilot", kind: "rules", target_rel: ".copilot/copilot-instructions.md", source_rel: "templates/sync/copilot-rules.md" },
  { id: "copilot_mcp", label: "copilot mcp", harness: "copilot", kind: "mcp", target_rel: ".copilot/mcp-config.json", source_rel: "templates/mcp/copilot.playwright.json" },
  { id: "pi_rules", label: "pi rules", harness: "pi", kind: "rules", target_rel: ".pi/agent/AGENTS.md", source_rel: "templates/sync/pi-rules.md" },
  { id: "pi_mcp", label: "pi mcp", harness: "pi", kind: "mcp", target_rel: ".pi/agent/mcp.json", source_rel: "templates/mcp/pi.playwright.json" },
  { id: "kilo_rules", label: "kilo rules", harness: "kilo", kind: "rules", target_rel: ".config/kilo/AGENTS.md", source_rel: "templates/sync/kilo-rules.md" },
  { id: "kilo_mcp", label: "kilo mcp", harness: "kilo", kind: "mcp", target_rel: ".config/kilo/kilo.jsonc", source_rel: "templates/mcp/kilo.playwright.json" },
  { id: "antigravity_rules", label: "antigravity rules", harness: "antigravity", kind: "rules", target_rel: ".gemini/AGENTS.md", source_rel: "templates/sync/antigravity-rules.md" },
  { id: "antigravity_mcp", label: "antigravity mcp", harness: "antigravity", kind: "mcp", target_rel: ".gemini/config/mcp_config.json", source_rel: "templates/mcp/antigravity.playwright.json" },
  { id: "grok_mcp", label: "grok build cli mcp", harness: "grok", kind: "mcp", target_rel: ".grok/config.toml", source_rel: "templates/mcp/grok.playwright.json" },
];

let settings: AppSettings = {
  appearance,
  app_font_size: "medium",
  workspace_path: null,
  // The conflict scenario turns the Codex config on: it shows the enforced key the user can keep.
  enabled_target_ids: TARGETS.map(t => t.id).filter(
    id =>
      (id !== "codex_config" || scenario === "conflict") &&
      id !== "claude_config" &&
      id !== "claude_skill_overrides" &&
      id !== "claude_code_mode" &&
      id !== "kilo_mcp" &&
      id !== "antigravity_mcp" &&
      id !== "grok_mcp",
  ),
  enabled_harness_ids: ["codex", "opencode", "claude", "cursor"],
  accent_color: colorParam("accent"),
  background_color: colorParam("bg"),
  foreground_color: colorParam("fg"),
  motion: "full",
  landing_view: "start",
  // The update scenario checks at startup, like a user who chose "daily".
  ...(scenario === "update" ? { update_check: "daily" as const } : {}),
  revision: 3,
};

/* ---- installation state ---- */

const SURFACE_LABELS: Record<SetupSurfaceId, string> = {
  open_code_config: "OpenCode config",
  open_code_agents: "OpenCode agents",
  open_code_rules: "OpenCode rules",
  codex_config: "Codex config",
  codex_agents: "Codex agents",
  codex_rules: "Codex rules",
  claude_rules: "Claude rules",
  claude_agents: "Claude agents",
  claude_config: "Claude config",
  skills: "Skills",
  cursor_agents: "Grok Build agents",
  cursor_mcp: "Grok Build MCP",
  copilot_rules: "Copilot rules",
  pi_rules: "Pi rules",
  kilo_rules: "Kilo rules",
  copilot_mcp: "Copilot MCP",
  pi_mcp: "Pi MCP",
  kilo_mcp: "Kilo MCP",
  antigravity_rules: "Antigravity rules",
  antigravity_mcp: "Antigravity MCP",
  grok_mcp: "Grok Build CLI MCP",
  workspace_bundle: "Workspace bundle",
};

const SURFACE_PATHS: Record<SetupSurfaceId, string> = {
  open_code_config: "~/.config/opencode/opencode.json",
  open_code_agents: "~/.config/opencode/agents",
  open_code_rules: "~/.config/opencode/AGENTS.md",
  codex_config: "~/.codex/config.toml",
  codex_agents: "~/.codex/agents",
  codex_rules: "~/.codex/AGENTS.md",
  claude_rules: "~/.claude/CLAUDE.md",
  claude_agents: "~/.claude/agents",
  claude_config: "~/.claude/settings.json",
  skills: "~/.claude/skills and ~/.agents/skills",
  cursor_agents: "~/.cursor/agents",
  cursor_mcp: "~/.cursor/mcp.json",
  copilot_rules: "~/.copilot/copilot-instructions.md",
  pi_rules: "~/.pi/agent/AGENTS.md",
  kilo_rules: "~/.config/kilo/AGENTS.md",
  copilot_mcp: "~/.copilot/mcp-config.json",
  pi_mcp: "~/.pi/agent/mcp.json",
  kilo_mcp: "~/.config/kilo/kilo.jsonc",
  antigravity_rules: "~/.gemini/AGENTS.md",
  antigravity_mcp: "~/.gemini/config/mcp_config.json",
  grok_mcp: "~/.grok/config.toml",
  workspace_bundle: "~/.config/riggverk",
};

const ALL_SURFACES = Object.keys(SURFACE_LABELS) as SetupSurfaceId[];
const LIGHT_MCP_SURFACES = ["copilot_mcp", "pi_mcp", "kilo_mcp", "antigravity_mcp", "grok_mcp"] as const;

function initialSurfaceStates(): Map<SetupSurfaceId, InstallationState> {
  const states = new Map<SetupSurfaceId, InstallationState>();
  for (const surface of ALL_SURFACES) states.set(surface, "current");
  switch (scenario) {
    case "fresh":
      for (const surface of ALL_SURFACES) states.set(surface, "not_installed");
      // A fresh profile has no old copies of the bundle to remove.
      states.set("workspace_bundle", "current");
      break;
    case "conflict":
      states.set("open_code_config", "update_available");
      states.set("open_code_rules", "update_available");
      states.set("claude_rules", "update_available");
      states.set("claude_agents", "update_available");
      states.set("skills", "conflict");
      // The owner set approvals_reviewer on purpose: the recorded digest no longer matches.
      states.set("codex_config", "conflict");
      states.set("cursor_mcp", "conflict");
      // Pi's file has comments, which the app does not edit; Kilo's entry has an update waiting.
      states.set("copilot_mcp", "not_installed");
      states.set("pi_mcp", "conflict");
      states.set("kilo_mcp", "update_available");
      break;
    case "empty":
      break;
    default:
      states.set("open_code_config", "update_available");
      states.set("open_code_rules", "update_available");
      states.set("claude_rules", "update_available");
      states.set("claude_agents", "update_available");
      states.set("skills", "update_available");
      states.set("codex_config", "unavailable");
      // The light harnesses are off until Settings turns them on; once on, nothing is installed yet.
      for (const surface of LIGHT_MCP_SURFACES) states.set(surface, "not_installed");
      break;
  }
  return states;
}

const surfaceStates = initialSurfaceStates();
let lastTransactionId: string | null = scenario === "fresh" ? null : "2026-09-28T19-02-40Z-c21a";
let transactionSeq = 0;

/* ---- rules files (managed base block) ---- */

const RULES_SURFACES: RulesSurfaceId[] = [
  "claude_rules",
  "codex_rules",
  "open_code_rules",
  "copilot_rules",
  "pi_rules",
  "kilo_rules",
  "antigravity_rules",
];

function isRulesSurface(surface: SetupSurfaceId): surface is RulesSurfaceId {
  return (RULES_SURFACES as SetupSurfaceId[]).includes(surface);
}

const MALFORMED_TEXT: Record<RulesMalformedReason, string> = {
  not_utf8: "file is not valid UTF-8",
  too_large: "file is larger than 4 MB",
  duplicate_begin: "more than one BEGIN base marker",
  duplicate_end: "more than one END base marker",
  missing_end: "BEGIN marker has no matching END marker",
  missing_begin: "END marker has no matching BEGIN marker",
  end_before_begin: "END marker appears before the BEGIN marker",
};

interface RulesVariant {
  state: InstallationState;
  file: RulesStatus;
}

const RULES_VARIANTS: Record<string, RulesVariant> = {
  edited: { state: "conflict", file: { layout: "block", refinement_lines: 2, conflict_reason: "base_block_edited", user_managed: false } },
  legacy: { state: "conflict", file: { layout: "legacy", refinement_lines: 0, conflict_reason: "legacy_diverged", user_managed: false } },
  malformed: { state: "conflict", file: { layout: "malformed", refinement_lines: 0, conflict_reason: "malformed_markers", malformed_reason: "missing_end", user_managed: false } },
  managed: { state: "current", file: { layout: "block", refinement_lines: 2, conflict_reason: "base_block_edited", user_managed: true } },
  update: { state: "update_available", file: { layout: "block", refinement_lines: 14, user_managed: false } },
  current: { state: "current", file: { layout: "block", refinement_lines: 3, user_managed: false } },
  absent: { state: "not_installed", file: { layout: "absent", refinement_lines: 0, user_managed: false } },
  /** Pi: `AGENTS.override.md` next to the rules file. */
  masked: { state: "conflict", file: { layout: "block", refinement_lines: 0, conflict_reason: "masked_by_override", user_managed: false } },
  /** Pi: a `CLAUDE.md` and no `AGENTS.md`. */
  peer: { state: "conflict", file: { layout: "absent", refinement_lines: 0, conflict_reason: "peer_context_file", user_managed: false } },
  /** Antigravity: the update would pass the 24,000 bytes it reads of one rules file. */
  too_large: { state: "conflict", file: { layout: "block", refinement_lines: 310, conflict_reason: "exceeds_harness_limit", user_managed: false } },
};

const rulesFiles = new Map<RulesSurfaceId, RulesStatus>();

function seedRules() {
  const set = (surface: RulesSurfaceId, variant: RulesVariant) => {
    rulesFiles.set(surface, { ...variant.file });
    surfaceStates.set(surface, variant.state);
  };
  const requested = RULES_VARIANTS[params.get("rules") ?? ""];
  switch (scenario) {
    case "fresh":
      for (const surface of RULES_SURFACES) set(surface, RULES_VARIANTS.absent!);
      break;
    case "conflict":
      set("claude_rules", requested ?? RULES_VARIANTS.edited!);
      set("codex_rules", RULES_VARIANTS.update!);
      set("open_code_rules", RULES_VARIANTS.legacy!);
      set("copilot_rules", RULES_VARIANTS.absent!);
      set("pi_rules", RULES_VARIANTS.masked!);
      set("kilo_rules", RULES_VARIANTS.update!);
      set("antigravity_rules", RULES_VARIANTS.too_large!);
      break;
    case "empty":
      for (const surface of RULES_SURFACES) set(surface, RULES_VARIANTS.current!);
      break;
    default:
      set("claude_rules", RULES_VARIANTS.update!);
      set("codex_rules", RULES_VARIANTS.current!);
      set("open_code_rules", { state: "update_available", file: { layout: "block", refinement_lines: 0, user_managed: false } });
      // The light harnesses are off until Settings turns them on; once on, nothing is installed yet.
      for (const surface of ["copilot_rules", "pi_rules", "kilo_rules", "antigravity_rules"] as const) {
        set(surface, RULES_VARIANTS.absent!);
      }
      break;
  }
}
seedRules();

/** What a file and its state were before a conversion, by transaction, so a rollback can restore them. */
const rulesSnapshots = new Map<string, Array<[RulesSurfaceId, RulesStatus, InstallationState]>>();

function rulesDetail(file: RulesStatus, state: InstallationState): string {
  const kept = file.refinement_lines === 0 ? "" : `; refinements: ${file.refinement_lines} line${file.refinement_lines === 1 ? "" : "s"} preserved`;
  if (file.user_managed) return "base updates available; you manage this file, so none are applied";
  switch (file.conflict_reason) {
    case "base_block_edited": return `base block was edited, left as is${kept}`;
    case "legacy_diverged": return "file differs from every shipped base, left as is";
    case "malformed_markers": return `base block markers are malformed (${MALFORMED_TEXT[file.malformed_reason ?? "missing_end"]}), left as is`;
    case "masked_by_override": return "an override file in the same folder masks this file, left as is";
    case "peer_context_file": return "another context file in this folder would be hidden by a new one, nothing written";
    case "exceeds_harness_limit": return "the file would pass the size limit of the harness, nothing written";
  }
  if (state === "update_available") return `base update available${kept}`;
  if (state === "not_installed") return "not installed";
  return `installed and current${kept}`;
}

function rulesFor(surface: SetupSurfaceId): RulesStatus | undefined {
  return isRulesSurface(surface) ? rulesFiles.get(surface) : undefined;
}

function convertible(file: RulesStatus | undefined): boolean {
  return file?.conflict_reason === "base_block_edited" || file?.conflict_reason === "legacy_diverged";
}

const RULES_BASE_LINES = [
  "# Global Agent Rules",
  "",
  "## Priority",
  "Repository reality overrides assumptions. Explicit user instructions override these defaults. Instructions after the Riggverk base block are the user's refinements and override the base where they conflict.",
  "",
  "## Communication",
  "Be direct, dense, technical, and concise. Respond in the user's language. Use English for code, comments, identifiers, commits, filenames, docs, and agent prompts.",
  "",
  "## Security",
  "Credential-bearing data is NO-PRINT. Never print, quote, or pass onward secrets, tokens, passwords, private keys, or raw env values.",
  "",
  "## Verification",
  "Never claim done without evidence. Verify with the lightest check that can falsify the change.",
];

function mockRulesDiff(surface: RulesSurfaceId, mode: RulesDiffMode): RulesDiffView {
  const file = rulesFiles.get(surface);
  const base = { surface, mode, compared_base: null as string | null, truncated: false };
  if (!file || file.layout === "absent") {
    return { ...base, from_label: "shipped base", to_label: "installed", applicable: false, note: "no rules file is installed", added: 0, removed: 0, diff: "" };
  }
  if (file.layout === "malformed") {
    return { ...base, from_label: "installed", to_label: "new", applicable: false, note: `base block markers are malformed: ${MALFORMED_TEXT[file.malformed_reason ?? "missing_end"]}`, added: 0, removed: 0, diff: "" };
  }
  if (mode === "edits") {
    const label = "shipped base sha256:5f3a91c0b2e4d6a8";
    return {
      ...base,
      from_label: label,
      to_label: "installed",
      applicable: true,
      note: "compared with the closest shipped base (4 lines differ)",
      compared_base: "sha256:5f3a91c0b2e4d6a8c1d2e3f4a5b6c7d8",
      added: 3,
      removed: 1,
      diff: [
        `--- ${label}`,
        "+++ installed",
        "@@ -5,7 +5,9 @@",
        " ",
        " ## Communication",
        "-Be direct, dense, technical, and concise. Respond in the user's language. Use English for code, comments, identifiers, commits, filenames, docs, and agent prompts.",
        "+Be direct and concise. Respond in the user's language, and match the language of existing user-facing copy.",
        "+Prefer short answers; no praise or filler.",
        " ",
        " ## Security",
        "+Never run destructive git commands without asking first.",
        " Credential-bearing data is NO-PRINT. Never print, quote, or pass onward secrets, tokens, passwords, private keys, or raw env values.",
        "",
      ].join("\n"),
    };
  }
  const refused = file.conflict_reason !== undefined;
  const from = refused ? "your base block" : "installed";
  const to = refused ? "new base" : "after update";
  return {
    ...base,
    from_label: from,
    to_label: to,
    applicable: !refused,
    note: refused ? "update refused: the managed base block was edited; this shows what the new base contains" : null,
    added: 3,
    removed: 1,
    diff: [
      `--- ${from}`,
      `+++ ${to}`,
      "@@ -9,3 +9,6 @@",
      " ## Security",
      "-Credential-bearing data is NO-PRINT.",
      "+Credential-bearing or credential-adjacent data is NO-PRINT. Never print, quote, or pass onward secrets, tokens, passwords, private keys, or raw env values.",
      "+",
      "+## Verification",
      "+Never claim done without evidence. Verify with the lightest check that can falsify the change.",
      "",
    ].join("\n"),
  };
}

function conversionResult(file: RulesStatus): string {
  const refinements = file.layout === "block"
    ? ["", "## Communication", "Be direct and concise. Respond in the user's language, and match the language of existing user-facing copy.", "Prefer short answers; no praise or filler.", "", "## My refinements", "Never run destructive git commands without asking first."]
    : ["", "## Communication", "Be direct and concise. Match the language of existing user-facing text.", "", "## Local tooling", "Use the project's task runner for builds and tests.", "Prefer small diffs."];
  return [
    "<!-- BEGIN RIGGVERK BASE: managed by Riggverk; edits inside are replaced on update; add refinements below END -->",
    ...RULES_BASE_LINES,
    "<!-- END RIGGVERK BASE -->",
    ...refinements,
    "",
  ].join("\n");
}

let rulesPreviewSeq = 0;
let rulesPreview: { surface: RulesSurfaceId; fingerprint: string; token: string } | null = null;

function mockRulesConversion(surface: RulesSurfaceId): RulesConversionPreview {
  const file = rulesFiles.get(surface);
  const refused = (reason: string): RulesConversionPreview => ({
    surface, applicable: false, reason, origin: null, compared_base: null, compared_base_changed_lines: null,
    moved_sections: [], removed_sections: [], result: "", diff: "", diff_truncated: false, plan_fingerprint: null, preview_token: null,
  });
  if (!file || file.layout === "absent") return refused("no rules file is installed");
  if (file.layout === "malformed") return refused("the base block markers are malformed; fix or remove them by hand first");
  if (file.conflict_reason === "masked_by_override") return refused("another file in the same folder masks this one, so the harness never reads it; remove or rename that file first");
  if (file.conflict_reason === "peer_context_file") return refused("the harness reads another context file in this folder; add the base to that file by hand or move it first");
  if (file.conflict_reason === "exceeds_harness_limit") return refused("the file would pass the size limit of the harness; shorten your text below the END marker first");
  if (!file || !convertible(file)) return refused("this file is managed by the base block already; use the regular update");
  const edited = file.layout === "block";
  rulesPreviewSeq += 1;
  rulesPreview = { surface, fingerprint: `rulesfp${rulesPreviewSeq}-${surface}`, token: `rulestok-${Date.now()}-${rulesPreviewSeq}` };
  return {
    surface,
    applicable: true,
    reason: null,
    origin: edited ? "edited_block" : "legacy_file",
    compared_base: "sha256:5f3a91c0b2e4d6a8c1d2e3f4a5b6c7d8",
    compared_base_changed_lines: edited ? 4 : 11,
    moved_sections: edited ? ["## Communication", "## My refinements"] : ["## Communication", "## Local tooling"],
    removed_sections: edited ? [] : ["## Priority", "## Verification"],
    result: conversionResult(file),
    diff: [
      "--- installed",
      "+++ after conversion",
      "@@ -1,6 +1,18 @@",
      "+<!-- BEGIN RIGGVERK BASE: managed by Riggverk; edits inside are replaced on update; add refinements below END -->",
      " # Global Agent Rules",
      " ",
      " ## Priority",
      "-Repository reality overrides assumptions.",
      "+Repository reality overrides assumptions. Explicit user instructions override these defaults.",
      "+<!-- END RIGGVERK BASE -->",
      "",
    ].join("\n"),
    diff_truncated: false,
    plan_fingerprint: rulesPreview.fingerprint,
    preview_token: rulesPreview.token,
  };
}

function applyRulesConversion(surface: RulesSurfaceId, fingerprint: string | null, token: string | null): SetupResult {
  const file = rulesFiles.get(surface);
  if (!rulesPreview || rulesPreview.surface !== surface || fingerprint !== rulesPreview.fingerprint) {
    throw new Error("Plan fingerprint mismatch: the file changed after preview. Re-run preview before applying.");
  }
  if (token !== rulesPreview.token) throw new Error("Preview token expired or already used. Re-run preview before applying.");
  if (!file || !convertible(file)) throw new Error("this file is managed by the base block already; use the regular update");
  rulesPreview = null;
  transactionSeq += 1;
  const id = `2026-10-06T08-40-00Z-${(0x9a00 + transactionSeq).toString(16)}`;
  rulesSnapshots.set(id, [[surface, { ...file }, surfaceStates.get(surface) ?? "conflict"]]);
  rulesFiles.set(surface, { layout: "block", refinement_lines: file.layout === "block" ? file.refinement_lines + 7 : 9, user_managed: false });
  surfaceStates.set(surface, "current");
  lastTransactionId = id;
  backups.unshift({ id, timestamp: new Date().toISOString(), path: `${BACKUP_ROOT}/${id}`, targets: [surface], file_count: 1 });
  recordSurfaceRun(id, surface, [SURFACE_PATHS[surface]]);
  return {
    success: true,
    transaction_id: id,
    applied: [SURFACE_PATHS[surface]],
    failed: [],
    rolled_back: [],
    manual_steps: [],
    message: `applied 1 · preserved 0 · failed 0 · transaction ${id} recorded`,
  };
}

function setRulesUserManaged(surface: RulesSurfaceId, userManaged: boolean) {
  const file = rulesFiles.get(surface);
  if (!file) throw new Error(`${surface} is not a rules surface`);
  if (userManaged && !convertible(file)) throw new Error("this file is not a conflict; there is nothing to leave as is");
  rulesFiles.set(surface, { ...file, user_managed: userManaged });
  surfaceStates.set(surface, userManaged ? "current" : "conflict");
}

/* ---- the Library's view of the rules files: refinements below the managed block ---- */

const DEFAULT_REFINEMENTS = [
  "",
  "## My refinements",
  "",
  "- Answer in the language I write in.",
  "- Prefer small, reviewable diffs.",
  "- Never run destructive git commands without asking first.",
  "",
].join("\n");

const rulesRefinements = new Map<RulesSurfaceId, string>();
const rulesRevisions = new Map<RulesSurfaceId, number>();

/** Like the backend's gate: the harness and its rules target are both on. */
function rulesSurfaceEnabled(surface: RulesSurfaceId): boolean {
  const targetId = surface === "open_code_rules" ? "opencode_rules" : surface;
  const harness = TARGETS.find(target => target.id === targetId)?.harness;
  return !!harness && settings.enabled_harness_ids.includes(harness) && settings.enabled_target_ids.includes(targetId);
}

/** Why the backend would refuse to edit the refinements of `file`, or null. */
function rulesFileRefusal(file: RulesStatus): string | null {
  if (file.conflict_reason === "masked_by_override") return "an override file in the same folder masks this file";
  if (file.conflict_reason === "peer_context_file") return "another context file in the same folder would be hidden by a new one";
  switch (file.layout) {
    case "absent": return "no file yet: install rules from the harness page first";
    case "legacy": return "no base block: convert or install first (harness page, v)";
    case "malformed": return MALFORMED_TEXT[file.malformed_reason ?? "missing_end"];
    default: return null;
  }
}

function enabledRulesFile(surface: RulesSurfaceId): RulesStatus {
  const file = rulesFiles.get(surface);
  if (!file) throw new Error(`Unknown surface ID: ${surface}`);
  if (!rulesSurfaceEnabled(surface)) throw new Error(`${SURFACE_LABELS[surface]} is disabled`);
  return file;
}

function rulesFileSummary(surface: RulesSurfaceId): RulesFileSummary {
  const file = rulesFiles.get(surface)!;
  const reason = rulesFileRefusal(file);
  return {
    surface,
    label: SURFACE_LABELS[surface],
    file: SURFACE_PATHS[surface],
    layout: file.layout,
    conflict: file.conflict_reason ?? null,
    malformed: file.malformed_reason ?? null,
    refinement_lines: file.refinement_lines,
    editable: reason === null,
    reason,
  };
}

function rulesFileContent(surface: RulesSurfaceId): RulesFileContent {
  const file = enabledRulesFile(surface);
  const summary = rulesFileSummary(surface);
  if (file.layout !== "block") return { ...summary, before: "", refinements: "", revision: null };
  return {
    ...summary,
    before: ["<!-- BEGIN RIGGVERK BASE: managed by Riggverk; edits inside are replaced on update; add refinements below END -->", ...RULES_BASE_LINES, "<!-- END RIGGVERK BASE -->", ""].join("\n"),
    refinements: rulesRefinements.get(surface) ?? DEFAULT_REFINEMENTS,
    revision: `mock-revision-${surface}-${rulesRevisions.get(surface) ?? 0}`,
  };
}

/** Like the backend: only the refinements of an editable file, and only while the file still has the opened revision. */
function saveRulesRefinements(surface: RulesSurfaceId, content: string, expectedRevision: string): ActionResult {
  const current = rulesFileContent(surface);
  if (!current.editable) throw new Error(`${current.label}: nothing written: ${current.reason}`);
  if (current.revision !== expectedRevision) {
    throw new Error(`${current.label}: nothing written: the file changed on disk since it was opened: reload it`);
  }
  if (content === current.refinements) return actionResult("save_rules_refinements", true, "unchanged");
  rulesRefinements.set(surface, content);
  rulesRevisions.set(surface, (rulesRevisions.get(surface) ?? 0) + 1);
  const lines = content.split("\n").filter(line => line.trim() !== "").length;
  rulesFiles.set(surface, { ...rulesFiles.get(surface)!, refinement_lines: lines });
  return actionResult("save_rules_refinements", true, "saved with backup");
}

/* ---- skill and agent files in conflict, or kept ---- */

const fileUnits = new Map<FilesSurfaceId, FileUnit[]>();

function mockFile(rel: string, state: FileUnit["state"], reason: FileUnit["reason"], bundleChanged = false): FileUnit["files"][number] {
  return { rel, state, reason, bundle_changed: bundleChanged };
}

function seedFileUnits() {
  if (scenario !== "conflict") return;
  fileUnits.set("skills", [
    {
      key: "skill:claude:tdd", kind: "skill", name: "tdd", folder: "~/.claude/skills", wanted: true, state: "conflict", reason: "edited",
      bundle_changed: false, read_by: ["Claude", "OpenCode", "Grok Build desktop"], files: [mockFile("SKILL.md", "conflict", "edited")], more_files: 0,
    },
    {
      key: "skill:agents:security-audit", kind: "skill", name: "security-audit", folder: "~/.agents/skills", wanted: true, state: "conflict", reason: "edited",
      bundle_changed: false, read_by: ["Codex", "OpenCode", "Grok Build desktop"], more_files: 0,
      files: [
        mockFile("HUNTING.md", "conflict", "edited"),
        mockFile("CLIENT-SIDE.md", "conflict", "unproven"),
        mockFile("assets/report.bin", "conflict", "unproven"),
        mockFile("scripts/deploy.sh", "conflict", "unproven"),
      ],
    },
    {
      key: "skill:claude:diagnose", kind: "skill", name: "diagnose", folder: "~/.claude/skills", wanted: true, state: "kept", reason: "edited",
      bundle_changed: true, read_by: ["Claude", "OpenCode", "Grok Build desktop"], files: [mockFile("SKILL.md", "kept", "edited", true)], more_files: 0,
    },
  ]);
  fileUnits.set("claude_agents", [
    {
      key: "agent:verifier", kind: "agent", name: "verifier", folder: "~/.claude/agents", wanted: true, state: "conflict", reason: "edited",
      bundle_changed: false, read_by: ["Claude"], files: [mockFile("verifier.md", "conflict", "edited")], more_files: 0,
    },
    {
      key: "agent:sentinel", kind: "agent", name: "sentinel", folder: "~/.claude/agents", wanted: true, state: "kept", reason: "unproven",
      bundle_changed: false, read_by: ["Claude"], files: [mockFile("sentinel.md", "kept", "unproven")], more_files: 0,
    },
  ]);
}

seedFileUnits();

function filesFor(surface: SetupSurfaceId): FilesStatus | undefined {
  const units = fileUnits.get(surface as FilesSurfaceId) ?? [];
  if (units.length === 0) return undefined;
  const files = units.flatMap(unit => unit.files);
  const sorted = [...units].sort((a, b) => Number(a.state === "kept") - Number(b.state === "kept"));
  return {
    conflicts: files.filter(file => file.state === "conflict").length,
    kept: files.filter(file => file.state === "kept").length,
    kept_updates: files.filter(file => file.state === "kept" && file.bundle_changed).length,
    units: sorted,
    more: 0,
  };
}

const DIFF_BODY: Record<string, string> = {
  "skill:claude:tdd/SKILL.md": ["--- yours", "+++ bundled", "@@ -8,5 +8,5 @@", " ## Loop", " ", "-1. Write one failing test for the behavior you want.", "+1. Write one failing test for one behavior.", " 2. Make it pass with the smallest change.", " 3. Refactor with the tests green.", ""].join("\n"),
  "skill:agents:security-audit/HUNTING.md": ["--- yours", "+++ bundled", "@@ -1,4 +1,6 @@", " # Hunting", " ", "-Start from the entry points you know.", "+Start from the trust boundaries.", "+Authorization: Bearer ghp_abcdefghijklmnopqrstuvwxyz0123456789", " Keep notes per boundary.", "+Fake session: prose stays readable", ""].join("\n"),
  "skill:claude:diagnose/SKILL.md": ["--- yours", "+++ bundled", "@@ -20,3 +20,4 @@", " ## Reproduce", " Build a loop that fails on demand.", "+Minimise it before you hypothesise.", ""].join("\n"),
  "agent:verifier/verifier.md": ["--- yours", "+++ bundled", "@@ -3,4 +3,4 @@", " name: verifier", "-description: Runs the checks.", "+description: Use after implementation to run non-destructive verification.", " tools: Read, Bash", ""].join("\n"),
  "agent:sentinel/sentinel.md": ["--- yours", "+++ bundled", "@@ -5,3 +5,3 @@", " Review the diff for security-sensitive mistakes.", "-Report findings.", "+Report findings with evidence.", ""].join("\n"),
};

function mockFileDiff(surface: FilesSurfaceId, key: string): FileDiffView {
  const unit = (fileUnits.get(surface) ?? []).find(candidate => candidate.key === key);
  if (!unit) throw new Error("this skill or agent has no conflicting or kept files right now");
  const files = unit.files.map((file): FileDiffView["files"][number] => {
    const base = {
      rel: file.rel, state: file.state, from_label: "yours", to_label: "bundled", installed: null, bundled: null, note: null,
      added: 0, removed: 0, truncated: false, diff: "",
    };
    const side = (bytes: number) => ({ bytes, digest: `sha256:${fakeHash(`${key}${file.rel}${bytes}`)}` });
    if (file.rel === "CLIENT-SIDE.md") {
      return { ...base, kind: "identical_text", installed: side(2144), bundled: side(2110), note: "differs only in line endings or trailing bytes" };
    }
    if (file.rel === "assets/report.bin") {
      return { ...base, kind: "binary", installed: side(48210), bundled: side(48190), note: "not text; sizes and digests only" };
    }
    if (file.rel === "scripts/deploy.sh") {
      return { ...base, kind: "withheld", installed: side(912), bundled: side(640), note: "contains key material, not shown" };
    }
    const diff = DIFF_BODY[`${key}/${file.rel}`] ?? "";
    const lines = diff.split("\n");
    return {
      ...base,
      kind: "text",
      installed: side(3012),
      bundled: side(2988),
      added: lines.filter(line => line.startsWith("+") && !line.startsWith("+++")).length,
      removed: lines.filter(line => line.startsWith("-") && !line.startsWith("---")).length,
      diff,
    };
  });
  return { name: unit.name, folder: unit.folder, files, more_files: 0, truncated: false };
}

function setFilesKept(surface: FilesSurfaceId, keys: string[], kept: boolean) {
  const units = fileUnits.get(surface) ?? [];
  if (keys.length === 0) throw new Error("name at least one skill or agent");
  for (const key of keys) {
    const unit = units.find(candidate => candidate.key === key);
    if (!unit) {
      if (kept) throw new Error("this skill or agent has no conflicting or kept files right now");
      continue;
    }
    unit.files = unit.files.map(file =>
      kept && file.state === "conflict"
        ? { ...file, state: "kept" as const, bundle_changed: false }
        : !kept && file.state === "kept"
          ? { ...file, state: "conflict" as const, bundle_changed: false }
          : file,
    );
    unit.state = unit.files.some(file => file.state === "conflict") ? "conflict" : "kept";
    unit.bundle_changed = unit.files.some(file => file.bundle_changed);
  }
  // The skills surface is only in conflict while a unit still blocks it.
  if (surface === "skills") {
    surfaceStates.set("skills", units.some(unit => unit.state === "conflict") ? "conflict" : "current");
  }
}

let takeBundledSeq = 0;
let takeBundledOpen: { surface: FilesSurfaceId; key: string; fingerprint: string; token: string; state: FileUnit["state"] } | null = null;
/** The unit a take bundled replaced, by transaction, so the rollback brings the conflict back. */
const takeBundledSnapshots = new Map<string, { surface: FilesSurfaceId; unit: FileUnit }>();

function mockTakeBundled(surface: FilesSurfaceId, keys: string[]): TakeBundledPreview {
  const [key] = keys;
  if (keys.length !== 1 || !key) throw new Error("the mock takes one skill or agent at a time");
  const diff = mockFileDiff(surface, key);
  const unit = (fileUnits.get(surface) ?? []).find(candidate => candidate.key === key)!;
  if (!unit.wanted) throw new Error("no bundled copy is wanted in this folder");
  takeBundledSeq += 1;
  const fingerprint = `${fakeHash(`take-bundled-${key}`)}${fakeHash(`seq-${takeBundledSeq}`)}`;
  const token = `tok-take-${takeBundledSeq}`;
  takeBundledOpen = { surface, key, fingerprint, token, state: unit.state };
  const prefix = surface === "skills" ? `skill-${unit.key.split(":")[1]}-${unit.name}` : `${surface.replace("_agents", "")}-agent-${unit.name}`;
  return {
    surface,
    units: [
      {
        key,
        name: unit.name,
        folder: unit.folder,
        more_files: 0,
        diff,
        files: unit.files.map(file => ({
          rel: file.rel,
          state: file.state,
          backup_name: `artifacts/${prefix}~${file.rel.replace(/\//g, "~")}`,
          installed_digest: `sha256:${fakeHash(`${key}${file.rel}mine`)}`,
          bundled_digest: `sha256:${fakeHash(`${key}${file.rel}bundled`)}`,
        })),
      },
    ],
    plan_fingerprint: fingerprint,
    preview_token: token,
  };
}

function applyTakeBundled(surface: FilesSurfaceId, keys: string[], fingerprint: string | null, token: string | null): SetupResult {
  const open = takeBundledOpen;
  const key = keys[0];
  if (!open || open.surface !== surface || open.key !== key || fingerprint !== open.fingerprint) {
    throw new Error("Plan fingerprint mismatch: the files changed after preview. Re-run preview before applying.");
  }
  if (token !== open.token) throw new Error("invalid or expired preview token");
  const units = fileUnits.get(surface) ?? [];
  const unit = units.find(candidate => candidate.key === key);
  if (!unit || unit.state !== open.state) {
    throw new Error("Plan fingerprint mismatch: the files changed after preview. Re-run preview before applying.");
  }
  takeBundledOpen = null;
  transactionSeq += 1;
  const id = `2026-10-06T08-50-00Z-${(0x9b00 + transactionSeq).toString(16)}`;
  takeBundledSnapshots.set(id, { surface, unit: { ...unit, files: unit.files.map(file => ({ ...file })) } });
  fileUnits.set(surface, units.filter(candidate => candidate.key !== key));
  if (surface === "skills") {
    surfaceStates.set("skills", units.some(candidate => candidate.key !== key && candidate.state === "conflict") ? "conflict" : "current");
  }
  lastTransactionId = id;
  const applied = unit.files.map(file => `${unit.folder}/${unit.kind === "skill" ? `${unit.name}/` : ""}${file.rel}`);
  backups.unshift({ id, timestamp: new Date().toISOString(), path: `${BACKUP_ROOT}/${id}`, targets: [surface], file_count: applied.length });
  recordSurfaceRun(id, surface, applied);
  return {
    success: true,
    transaction_id: id,
    applied,
    failed: [],
    rolled_back: [],
    manual_steps: [],
    message: `applied ${applied.length} · preserved 0 · failed 0 · transaction ${id} recorded`,
  };
}

/* ---- Codex config: enforced keys the user keeps ---- */

const CODEX_CONFIG_REASON =
  "approvals_reviewer differs from Riggverk's and changed since Riggverk wrote the file, so nothing is written; m keeps your value";

let codexConfigKeys: { kept: CodexConfigKey[]; differing: CodexConfigKey[] } = {
  kept: [],
  differing: scenario === "conflict" ? [{ key: "approvals_reviewer", value: "auto_review" }] : [],
};

function codexConfigDetail(state: InstallationState): string | null {
  const { kept, differing } = codexConfigKeys;
  if (state === "conflict" && differing.length > 0) return CODEX_CONFIG_REASON;
  if (kept.length > 0) return `you keep ${kept.map(item => `${item.key} = ${item.value}`).join(", ")}; other managed keys follow Riggverk`;
  return null;
}

function setCodexConfigKept(kept: boolean) {
  if (kept) {
    if (codexConfigKeys.differing.length === 0) {
      throw new Error("no enforced key differs from the bundled config; there is nothing to keep");
    }
    codexConfigKeys = { kept: [...codexConfigKeys.kept, ...codexConfigKeys.differing], differing: [] };
    surfaceStates.set("codex_config", "current");
  } else if (codexConfigKeys.kept.length > 0) {
    // The value is still the user's, and the recorded digest still does not match: a conflict again.
    codexConfigKeys = { kept: [], differing: [...codexConfigKeys.kept, ...codexConfigKeys.differing] };
    surfaceStates.set("codex_config", "conflict");
  }
}

/** Riggverk's value for each enforced key, as the bundled config sets them. */
const CODEX_RIGGVERK_VALUES: Record<string, string> = {
  approval_policy: "on-request",
  approvals_reviewer: "user",
  sandbox_mode: "workspace-write",
  "apps._default.approvals_reviewer": "user",
  "apps._default.default_tools_approval_mode": "prompt",
};

/** What Riggverk writes for each kept or differing key. */
function codexConfigExpected(): CodexConfigKey[] {
  return [...codexConfigKeys.kept, ...codexConfigKeys.differing].flatMap(item => {
    const value = CODEX_RIGGVERK_VALUES[item.key];
    return value === undefined ? [] : [{ key: item.key, value }];
  });
}

let codexDefaultsSeq = 0;
let codexDefaultsOpen: { fingerprint: string; token: string; keys: CodexConfigKey[] } | null = null;
/** The differing keys a reset replaced, by transaction, so the rollback brings them back. */
const codexDefaultsSnapshots = new Map<string, CodexConfigKey[]>();

function mockCodexDefaults(): CodexConfigDefaultsPreview {
  const { differing } = codexConfigKeys;
  if (differing.length === 0) {
    throw new Error("no enforced key differs from the bundled config; there is nothing to reset");
  }
  codexDefaultsSeq += 1;
  const keys = differing.map(item => ({ key: item.key, yours: item.value, riggverk: CODEX_RIGGVERK_VALUES[item.key] ?? "" }));
  const fingerprint = `${fakeHash(`codex-defaults-${keys.map(item => item.key).join(",")}`)}${fakeHash(`seq-${codexDefaultsSeq}`)}`;
  const token = `tok-codex-defaults-${codexDefaultsSeq}`;
  codexDefaultsOpen = { fingerprint, token, keys: [...differing] };
  return {
    keys,
    diff: keys.flatMap(item => [`- ${item.key} = ${JSON.stringify(item.yours)}`, `+ ${item.key} = ${JSON.stringify(item.riggverk)}`]).join("\n"),
    plan_fingerprint: fingerprint,
    preview_token: token,
  };
}

function applyCodexDefaults(fingerprint: string | null, token: string | null): SetupResult {
  const open = codexDefaultsOpen;
  if (!open || fingerprint !== open.fingerprint || open.keys.length !== codexConfigKeys.differing.length) {
    throw new Error("Plan fingerprint mismatch: the config changed after preview. Re-run preview before applying.");
  }
  if (token !== open.token) throw new Error("invalid or expired preview token");
  codexDefaultsOpen = null;
  transactionSeq += 1;
  const id = `2026-10-06T08-55-00Z-${(0x9c00 + transactionSeq).toString(16)}`;
  codexDefaultsSnapshots.set(id, open.keys);
  codexConfigKeys = { kept: codexConfigKeys.kept, differing: [] };
  surfaceStates.set("codex_config", "current");
  lastTransactionId = id;
  backups.unshift({ id, timestamp: new Date().toISOString(), path: `${BACKUP_ROOT}/${id}`, targets: ["codex_config"], file_count: 1 });
  recordSurfaceRun(id, "codex_config", [SURFACE_PATHS.codex_config]);
  return {
    success: true,
    transaction_id: id,
    applied: ["Codex config"],
    failed: [],
    rolled_back: [],
    manual_steps: [],
    message: `applied 1 · preserved 0 · failed 0 · transaction ${id} recorded`,
  };
}

/** The mock data folder: the old copies an update removes, and what it leaves alone. */
const MOCK_OLD_COPIES = 133;

function surfaceDetail(surface: SetupSurfaceId, state: InstallationState): string {
  if (surface === "workspace_bundle") {
    return state === "update_available" ? `${MOCK_OLD_COPIES} old copies to remove` : state === "current" ? "none" : "unavailable";
  }
  switch (state) {
    case "current": return `installed · ${BUNDLE_DIGEST}`;
    case "update_available": return `bundle ${BUNDLE_DIGEST} → installed ${INSTALLED_DIGEST}`;
    case "conflict":
      return surface === "pi_mcp"
        ? "the file has comments; the app edits strict JSON only and writes nothing"
        : `${SURFACE_PATHS[surface]} modified locally since install; preserved`;
    case "not_installed": return "not installed";
    case "unavailable": return "target disabled in settings";
  }
}

const STATE_RANK: Record<InstallationState, number> = {
  current: 0, unavailable: 1, not_installed: 2, update_available: 3, conflict: 4,
};

function installationStatus(surfaces: SetupSurfaceId[]): InstallationStatus {
  const rows: SurfaceInstallationStatus[] = surfaces.map(surface => {
    const state = surfaceStates.get(surface) ?? "not_installed";
    const file = rulesFor(surface);
    return {
      surface,
      label: SURFACE_LABELS[surface],
      state,
      detail: file ? rulesDetail(file, state) : ((surface === "codex_config" && codexConfigDetail(state)) || surfaceDetail(surface, state)),
      ...(file ? { rules: { ...file } } : {}),
      ...(surface === "codex_config" && (codexConfigKeys.kept.length > 0 || codexConfigKeys.differing.length > 0)
        ? { codex_config: { kept: [...codexConfigKeys.kept], differing: [...codexConfigKeys.differing], expected: codexConfigExpected() } }
        : {}),
      ...(filesFor(surface) ? { files: filesFor(surface) } : {}),
      ...(surface === "workspace_bundle"
        ? { data_folder: { personal_docs: scenario === "fresh" ? 0 : 2, ownership_records: scenario !== "fresh", left_in_place: 0 } }
        : {}),
    };
  });
  const counts = { create_count: 0, update_count: 0, remove_count: 0, conflict_count: 0, kept_count: 0 };
  for (const row of rows) {
    if (row.state === "not_installed") counts.create_count += 1;
    if (row.state === "update_available" && row.surface === "workspace_bundle") counts.remove_count += MOCK_OLD_COPIES;
    else if (row.state === "update_available") counts.update_count += 1;
    // Like the backend: every conflicting file counts, the files the user keeps do not.
    if (row.files) counts.conflict_count += row.files.conflicts;
    else if (row.state === "conflict") counts.conflict_count += 1;
    counts.kept_count += row.files?.kept ?? 0;
  }
  const state = rows.reduce<InstallationState>(
    (worst, row) => (STATE_RANK[row.state] > STATE_RANK[worst] ? row.state : worst),
    "current",
  );
  const summaryParts = [
    counts.create_count && `${counts.create_count} to create`,
    counts.update_count && `${counts.update_count} to update`,
    counts.conflict_count && `${counts.conflict_count} conflicts`,
  ].filter(Boolean);
  // Like the backend, a rules conflict is named by its artifact label; the reason is in `rules` and `detail`.
  const conflicts = rows.filter(row => row.state === "conflict").map(row => (row.rules ? row.label : row.detail));
  return {
    state,
    summary: summaryParts.length ? summaryParts.join(", ") : "everything current",
    counts,
    conflict_details: conflicts.length ? conflicts : undefined,
    surfaces: rows,
  };
}

function plannedOperation(surface: SetupSurfaceId): PlannedOperation {
  const state = surfaceStates.get(surface) ?? "not_installed";
  const kindByState: Record<InstallationState, OperationKind> = {
    current: "no_change",
    update_available: "update",
    not_installed: "create",
    conflict: "conflict",
    unavailable: "unavailable",
  };
  // A rules file the user keeps is not planned for writing; the plan lists it as a manual step.
  const kind: OperationKind = rulesFor(surface)?.user_managed ? "manual" : kindByState[state];
  const path = SURFACE_PATHS[surface];
  const summaryByKind: Record<OperationKind, string> = {
    no_change: `${SURFACE_LABELS[surface]} is current`,
    create: `Create ${path}`,
    update: `Update ${path} (bundle ${BUNDLE_DIGEST} → installed ${INSTALLED_DIGEST})`,
    remove: `Remove ${path}`,
    conflict: `Conflict in ${path}`,
    manual: `Manual step for ${path}`,
    unavailable: `${SURFACE_LABELS[surface]} is disabled in settings`,
  };
  // The active pack skills ride on the folder lines like the backend's, which name them in `pack_writes` with the
  // enabled harnesses that read each folder. A skill with privileged keys gets a line of its own there; the mock has none.
  // A pack skill the Library disabled is removed instead, on a `-` line of its own per folder.
  const activePack = packLibrary.skills.filter(skill => skill.state === "active" && !skill.privileged?.length);
  const packSkills = activePack.filter(skill => !disabledSkills.has(skill.name));
  const removedPack = activePack.filter(skill => disabledSkills.has(skill.name));
  // A bundled skill the Library disabled is not written (a fresh install writes only the ones that are on).
  const inFolders = skills.filter(skill => !disabledSkills.has(skill.name)).length + packSkills.length;
  const readersOf = (folder: SkillReadFolder) => settings.enabled_harness_ids.filter(harness => SKILL_READ_FOLDERS[harness].includes(folder));
  const packWritesOn = (line: number, folder: SkillReadFolder): PackWrite[] => {
    const packs = [...new Set(packSkills.map(skill => skill.pack))];
    return packs.map(pack => ({ line, pack, skills: packSkills.filter(skill => skill.pack === pack).length, harnesses: readersOf(folder) }));
  };
  const REMOVE_FOLDERS = ["agents", "claude"] as const satisfies readonly SkillReadFolder[];
  const removedLines = removedPack.flatMap(skill => REMOVE_FOLDERS.map(folder => `- ${SKILL_FOLDER_PATHS[folder]}/${skill.name} (1 file; disabled)`));
  const removedWrites = (first: number): PackWrite[] =>
    removedPack.flatMap((skill, index) =>
      REMOVE_FOLDERS.map((folder, offset) => ({ line: first + index * REMOVE_FOLDERS.length + offset, pack: skill.pack, skills: 1, harnesses: readersOf(folder) })),
    );
  const skillsUpdate = kind === "update" && surface === "skills";
  const details =
    skillsUpdate
      ? [
        `+ ~/.agents/skills (${inFolders} skills, ${inFolders} files)`,
        `~ ~/.claude/skills (${inFolders} skills, ${inFolders} files)`,
        `- $CODEX_HOME/skills (${skills.length} skills, ${skills.length} files, owned copies)`,
        ...removedLines,
        "! ~/.cursor/skills/tdd (edited, kept)",
      ]
      : kind === "update" && surface === "claude_agents"
        ? ["+ create agents/sentinel.md", "~ update agents/verifier.md"]
        : kind === "update" && surface === "open_code_config"
          // One line per managed key the merge changes in the user's files; objects by shape only.
          ? [
            "~ opencode.json share (now \"manual\"; becomes \"disabled\")",
            "~ opencode.json snapshot (not set now; becomes true)",
            "~ opencode.json lsp (now your settings with 1 entry: elixir-ls; becomes true)",
            "~ opencode.json permission (now your settings with 3 entries: edit, bash, webfetch; becomes Riggverk's settings with 16 entries: *, external_directory, doom_loop, ...)",
            "~ opencode.json mcp.playwright (your entry is replaced by Riggverk's)",
            "~ tui.json theme (now \"gruvbox\"; becomes \"system\")",
          ]
          : undefined;
  return {
    surface,
    kind,
    summary: summaryByKind[kind],
    details,
    conflict_description:
      kind === "conflict" ? `${path} was modified locally since install; it is preserved and skipped.` : null,
    manual_step: kind === "manual" ? `${path} is left as is; convert it in the app or hand it back to take base updates` : null,
    ...(skillsUpdate && inFolders > packSkills.length ? { bundled_readers: { 0: readersOf("agents"), 1: readersOf("claude") } } : {}),
    ...(skillsUpdate && activePack.length > 0 ? { pack_writes: [...packWritesOn(0, "agents"), ...packWritesOn(1, "claude"), ...removedWrites(3)] } : {}),
  };
}

function setupPlan(surfaces: SetupSurfaceId[]): SetupPlan {
  const operations = surfaces.map(plannedOperation);
  const pending = operations.filter(op => op.kind === "create" || op.kind === "update" || op.kind === "remove");
  const conflicts = operations.filter(op => op.kind === "conflict");
  const summaryParts = [
    pending.filter(op => op.kind === "create").length && `${pending.filter(op => op.kind === "create").length} to create`,
    pending.filter(op => op.kind === "update").length && `${pending.filter(op => op.kind === "update").length} to update`,
    conflicts.length && `${conflicts.length} conflicts preserved`,
  ].filter(Boolean);
  return {
    operations,
    synced: operations.filter(op => op.kind === "no_change").map(op => op.surface),
    conflicts,
    manual_steps: [],
    summary: summaryParts.length ? summaryParts.join(", ") : "nothing to do",
    has_pending_changes: pending.length > 0,
    is_blocked: pending.length === 0 && conflicts.length > 0,
    plan_fingerprint: pending.length ? `fp-${surfaces.join("+")}-${transactionSeq}` : null,
    preview_token: pending.length ? `tok-${Date.now()}` : null,
  };
}

/** The version `?mock=update` offers. */
// Always newer than the running build, including at a change of month.
const MOCK_UPDATE_VERSION = APP_VERSION.replace(/\d+$/, counter => String(Number(counter) + 1));

/** The last uninstall preview, like the backend's: apply needs its fingerprint and its one-time token, and spends them. */
let uninstallPreview: { fingerprint: string; token: string } | null = null;

/** The last install preview, like the backend's: apply needs its fingerprint and its one-time token, and spends them. */
let setupPreview: { surfaces: SetupSurfaceId[]; fingerprint: string; token: string } | null = null;
/** What each install run changed, to put the surfaces back when it is undone. */
const installSnapshots = new Map<string, Array<[SetupSurfaceId, InstallationState]>>();
/** The rules files an install run wrote over, by transaction, so its rollback puts them back too. */
const installRulesSnapshots = new Map<string, Array<[RulesSurfaceId, RulesStatus]>>();

/**
 * Like the backend's gate for a surface the UI names with its targets off while its harness is on (`RETIRING_SURFACES`):
 * it is planned only while the app's values are still in the file. The mock writes none there, so it drops the surface.
 * A surface of a harness that is off is answered as before.
 */
function gateRetiring(surfaces: SetupSurfaceId[]): SetupSurfaceId[] {
  return surfaces.filter(surface => {
    const harness = harnessForSurface(surface);
    const harnessOn = harness === null || settings.enabled_harness_ids.includes(harness);
    return !RETIRING_SURFACES.includes(surface) || !harnessOn || isSurfaceEnabled(settings, surface);
  });
}

function previewSetup(surfaces: SetupSurfaceId[]): SetupPlan {
  const plan = setupPlan(surfaces);
  setupPreview = plan.plan_fingerprint && plan.preview_token ? { surfaces, fingerprint: plan.plan_fingerprint, token: plan.preview_token } : null;
  return plan;
}

function checkSetupPreview(surfaces: SetupSurfaceId[], fingerprint: string | null, token: string | null): void {
  if (!fingerprint) throw new Error("Plan fingerprint required. Re-run preview before applying.");
  if (!token) throw new Error("Preview token required. Re-run preview before applying.");
  // The review applies the surfaces that need it, a part of what was previewed.
  if (!setupPreview || !surfaces.every(surface => setupPreview!.surfaces.includes(surface)) || setupPreview.fingerprint !== fingerprint) {
    throw new Error("Plan fingerprint mismatch: state changed after preview. Re-run preview before applying.");
  }
  if (setupPreview.token !== token) throw new Error("Preview token expired or already used. Re-run preview before applying.");
  setupPreview = null;
}

function applyPlan(surfaces: SetupSurfaceId[]): SetupResult {
  const applied: string[] = [];
  const operations = surfaces.map(plannedOperation);
  const before: Array<[SetupSurfaceId, InstallationState]> = [];
  const changes: SetupHistoryEntry["changes"] = [];
  const rulesBefore: Array<[RulesSurfaceId, RulesStatus]> = [];
  for (const surface of surfaces) {
    const state = surfaceStates.get(surface);
    if (state === "not_installed" || state === "update_available") {
      before.push([surface, state]);
      changes.push({ surface, kind: state === "not_installed" ? "create" : "update", path: SURFACE_PATHS[surface], applied: true, restored: false });
      surfaceStates.set(surface, "current");
      // A rules file Riggverk writes is the managed block, as the backend would read it back; a new one has no refinements.
      const rules = rulesFiles.get(surface as RulesSurfaceId);
      if (rules) {
        rulesBefore.push([surface as RulesSurfaceId, { ...rules }]);
        rulesFiles.set(surface as RulesSurfaceId, rules.layout === "block" ? { ...rules } : { layout: "block", refinement_lines: 0, user_managed: false });
      }
      applied.push(SURFACE_PATHS[surface]);
      if (surface === "open_code_config") {
        installedModelSelection = { ...modelSelection };
        opencodeTemplateUpdate = false;
      }
    }
  }
  transactionSeq += 1;
  lastTransactionId = `2026-10-06T08-31-12Z-${(0x7f1c + transactionSeq).toString(16)}`;
  backups.unshift({
    id: lastTransactionId,
    timestamp: new Date().toISOString(),
    path: `${BACKUP_ROOT}/${lastTransactionId}`,
    targets: surfaces,
    file_count: applied.length,
  });
  installSnapshots.set(lastTransactionId, before);
  if (before.some(([surface]) => surface === "skills")) {
    skillSnapshots.set(lastTransactionId, installedNames);
    installedNames = selectedNames();
  }
  installRulesSnapshots.set(lastTransactionId, rulesBefore);
  recordInstallRun(lastTransactionId, surfaces, changes, operations);
  return {
    success: true,
    transaction_id: lastTransactionId,
    applied,
    failed: [],
    rolled_back: [],
    manual_steps: [],
    message: `applied ${applied.length} · preserved ${surfaces.length - applied.length} · failed 0 · transaction ${lastTransactionId} recorded`,
  };
}

/** A run that updated files of one surface (a conversion, Riggverk's defaults, a bundled version): in the history too. */
function recordSurfaceRun(id: string, surface: SetupSurfaceId, paths: string[]): void {
  recordInstallRun(id, [surface], paths.map(path => ({ surface, kind: "update", path, applied: true, restored: false })), []);
}

/** A finished install run in the history, newest first; the offer to undo moves to it, like the backend's. */
function recordInstallRun(id: string, surfaces: SetupSurfaceId[], changes: SetupHistoryEntry["changes"], operations: PlannedOperation[]): void {
  const now = String(Date.now() * 1_000_000);
  for (const entry of historyLog) {
    entry.is_newest_completed = false;
    entry.undoable = false;
  }
  const harnesses = [...new Set(changes.map(change => harnessForSurface(change.surface)).filter((harness): harness is InstallAgent => harness !== null))];
  historyLog.unshift({
    transaction_id: id,
    created_at: now,
    finished_at: now,
    status: "applied",
    surfaces,
    harnesses,
    changes,
    operation_counts: {
      create: changes.filter(change => change.kind === "create").length,
      update: changes.filter(change => change.kind === "update").length,
      remove: 0,
    },
    backup_files: changes.length,
    is_newest_completed: true,
    undoable: changes.length > 0,
    receipt: {
      synced: operations.filter(op => op.kind === "no_change").map(op => op.surface),
      left_for_you: operations.flatMap((op): Array<{ surface: SetupSurfaceId; reason: "conflict" | "manual" }> =>
        op.kind === "conflict" ? [{ surface: op.surface, reason: "conflict" }] : op.kind === "manual" ? [{ surface: op.surface, reason: "manual" }] : [],
      ),
    },
  });
}

/* ---- backups ---- */

const backups: BackupRunSummary[] = scenario === "fresh"
  ? []
  : [
    { id: "2026-09-28T19-02-40Z-c21a", timestamp: "2026-09-28T19:02:40Z", path: `${BACKUP_ROOT}/2026-09-28T19-02-40Z-c21a`, targets: ["claude_rules", "claude_agents"], file_count: 6 },
    { id: "2026-09-14T08-12-03Z-1b9e", timestamp: "2026-09-14T08:12:03Z", path: `${BACKUP_ROOT}/2026-09-14T08-12-03Z-1b9e`, targets: ["codex_rules", "opencode_config"], file_count: 3 },
  ];

function backupDetails(runId: string): BackupRunDetails {
  const run = backups.find(b => b.id === runId);
  if (!run) throw new Error(`backup ${runId} not found`);
  return {
    id: run.id,
    timestamp: run.timestamp,
    path: run.path,
    files: run.targets.map(target => ({
      target_id: target,
      filename: `${target}.md`,
      backup_path: `${run.path}/${target}.md`,
      backup_size: 2048,
      current_path: `${HOME}/${target}.md`,
      current_exists: true,
      current_status: "changed",
    })),
  };
}

/* ---- status + diagnostics ---- */

function diagnostics(): WorkspaceDiagnostics {
  const valid = scenario !== "error";
  const enabled = new Set(settings.enabled_target_ids);
  return {
    candidate_path: settings.workspace_path ?? WORKSPACE,
    resolved_path: valid ? settings.workspace_path ?? WORKSPACE : null,
    valid,
    // Like the backend: only the folder itself decides (a link, a file, a missing override folder).
    error: valid ? null : "the folder is a symlink",
    enabled_rule_targets: TARGETS.filter(t => t.kind === "rules" && enabled.has(t.id)).length,
    total_rule_targets: TARGETS.filter(t => t.kind === "rules").length,
    enabled_config_targets: TARGETS.filter(t => t.kind === "config" && enabled.has(t.id)).length,
    total_config_targets: TARGETS.filter(t => t.kind === "config").length,
    backup_root: BACKUP_ROOT,
    backup_root_exists: backups.length > 0,
  };
}

/* ---- runtime health ---- */

function codexHealth(): CodexRuntimeHealth {
  const fresh = scenario === "fresh";
  const rulesOn = settings.enabled_target_ids.includes("codex_rules");
  const agentsOn = settings.enabled_target_ids.includes("codex_agents");
  const configOn = settings.enabled_target_ids.includes("codex_config");
  // Codex reads AGENTS.override.md instead of AGENTS.md when it has content, which drops the base.
  const override = scenario === "conflict";
  const overrideDetail = `${HOME}/.codex/AGENTS.override.md exists and replaces AGENTS.md; the Riggverk base block is not loaded until it is removed or emptied`;
  const status = fresh ? "missing" : "synced";
  return {
    off_parts: [["rules", rulesOn], ["agents", agentsOn], ["config", configOn]].filter(([, on]) => !on).map(([name]) => name as string),
    checked_version: "0.179.0",
    status,
    rules_status: rulesOn ? status : "off",
    rules_source_path: `${WORKSPACE}/templates/sync/codex-rules.md`,
    rules_installed_path: `${HOME}/.codex/AGENTS.md`,
    skills_status: status,
    skills_synced_count: fresh ? 0 : 18,
    skills_expected_count: 18,
    skills_missing_count: fresh ? 18 : 0,
    skills_diverged_count: 0,
    legacy_skills_path: `${HOME}/.codex/skills`,
    legacy_skills_migratable_count: 0,
    legacy_skills_conflict_count: 0,
    agents_status: agentsOn ? status : "off",
    bundled_agent_count: 6,
    installed_bundled_agent_count: fresh ? 0 : 6,
    extra_installed_agent_count: 0,
    agent_mismatches: [],
    config_status: !configOn ? "off" : scenario === "conflict" && codexConfigKeys.differing.length > 0 ? "diverged" : "manual",
    config_kept: configOn ? codexConfigKeys.kept.map(item => item.key) : [],
    template_config_path: `${WORKSPACE}/templates/codex/config.toml`,
    installed_config_path: `${HOME}/.codex/config.toml`,
    approval_policy: fresh ? null : "on-request",
    sandbox_mode: fresh ? null : "workspace-write",
    checks: [
      { id: "cli", label: "codex cli", status: "ok", detail: "codex 0.42.0" },
      ...(rulesOn ? [{ id: "rules", label: "rules", status: fresh ? "missing" : "ok", detail: fresh ? "not installed" : "synced" }] : []),
      ...(override ? [{ id: "rules_override", label: "AGENTS.override.md replaces AGENTS.md", status: "warn", detail: overrideDetail }] : []),
    ],
    warnings: override ? [overrideDetail] : [],
    summary: fresh ? "Codex is not set up yet." : "Codex rules, agents and skills are current.",
    next_action: fresh ? "Install Codex surfaces." : "Nothing to do.",
  };
}

function opencodeHealth(): OpenCodeRuntimeHealth {
  const rulesOn = settings.enabled_target_ids.includes("opencode_rules");
  const agentsOn = settings.enabled_target_ids.includes("opencode_agents");
  const configOn = settings.enabled_target_ids.includes("opencode_config");
  const fresh = surfaceStates.get("open_code_config") === "not_installed";
  const divergedKeys = [...new Set([...(opencodeTemplateUpdate ? ["model", "lsp"] : []), ...opencodeModelDivergedKeys()])];
  const update = divergedKeys.length > 0;
  const status = !rulesOn && !agentsOn && !configOn ? "off" : fresh && (agentsOn || configOn) ? "missing" : update && configOn ? "stale" : "synced";
  const installedSubagent = installedModelSelection.subagent_model || null;
  const installedCritic = installedModelSelection.critic_model || installedSubagent;
  return {
    off_parts: [["rules", rulesOn], ["agents", agentsOn], ["config", configOn]].filter(([, on]) => !on).map(([name]) => name as string),
    checked_version: "1.19.3",
    status,
    template_config_path: `${WORKSPACE}/templates/opencode.json`,
    installed_config_path: `${HOME}/.config/opencode/opencode.json`,
    checks: [
      ...(configOn ? [{ id: "config", label: "config", status, detail: update ? "template changed" : "synced" }] : []),
      ...(agentsOn ? [{ id: "agents", label: "agents", status: fresh ? "missing" : "ok", detail: fresh ? "0/6" : "6/6" }] : []),
    ],
    default_agent: fresh ? null : "claude",
    model: fresh ? null : installedModelSelection.model,
    small_model: fresh ? null : installedModelSelection.small_model,
    subagent_model: fresh || (!modelSelection.critic_model && installedCritic !== installedSubagent) ? null : installedSubagent,
    critic_model: fresh ? null : installedCritic,
    autoupdate: "true",
    snapshot: true,
    bundled_agent_count: 6,
    installed_bundled_agent_count: fresh ? 0 : 6,
    extra_installed_agent_count: 0,
    agent_mismatches: [],
    warnings: [],
    cli: { status: "supported", version: "1.19.3", major: 1, detail: "OpenCode 1.19.3" },
    cli_unverified: null,
    config_status: !configOn ? "off" : fresh ? "missing" : update ? "diverged" : "synced",
    config_diverged_keys: configOn ? divergedKeys : [],
    rules_status: !rulesOn ? "off" : fresh ? "missing" : "synced",
    playwright_mcp_version: fresh ? null : "0.0.83",
    config_precedence: { installed_not_strict: [], sibling_files: [], env_vars: [], system_managed_paths: [] },
    template_tui_path: `${WORKSPACE}/templates/opencode-tui.json`,
    installed_tui_path: `${HOME}/.config/opencode/tui.json`,
    tui_status: !configOn ? "off" : fresh ? "missing" : update ? "diverged" : "synced",
    tui_diverged_keys: configOn && update ? ["theme", "mouse"] : [],
    generated_snapshot_base_path: `${WORKSPACE}/templates/opencode.json`,
    generated_snapshot_policy_path: `${WORKSPACE}/templates/opencode-policy.json`,
    generated_snapshot_path: `${WORKSPACE}/generated/opencode.json`,
    generated_snapshot_status: "current",
    generated_snapshot_detail: "generated from template + policy",
    summary: status === "off" ? "OpenCode targets are switched off." : status === "missing" ? "OpenCode is not set up yet." : status === "stale" ? "OpenCode config has an update available." : "OpenCode is current.",
    next_action: status === "off" ? "No runtime action needed." : status === "missing" ? "Install OpenCode surfaces." : status === "stale" ? "Update OpenCode." : "Nothing to do.",
  };
}

function cursorHealth(): CursorProfileHealth {
  const fresh = scenario === "fresh";
  const setupOn = settings.enabled_target_ids.includes("cursor_setup");
  const mcpConflict = setupOn && surfaceStates.get("cursor_mcp") === "conflict";
  return {
    off_parts: setupOn ? [] : ["agents", "mcp"],
    checked_version: null,
    status: fresh ? "missing" : mcpConflict ? "diverged" : "synced",
    profile_root: `${HOME}/.cursor`,
    profile_root_source: "default",
    workspace_resources_status: fresh ? "missing" : "current",
    manifest_status: fresh ? "missing" : "current",
    user_rules_status: "manual",
    global_agents_status: !setupOn ? "off" : fresh ? "missing" : "synced",
    global_agents_count: fresh ? 0 : 6,
    expected_global_agents_count: 6,
    global_skills_status: fresh ? "missing" : "synced",
    global_skills_count: fresh ? 0 : 18,
    expected_global_skills_count: 18,
    mcp_status: !setupOn ? "off" : fresh ? "missing" : mcpConflict ? "diverged" : "synced",
    legacy_permission_cleanup_status: "clean",
    warnings: mcpConflict ? ["~/.cursor/mcp.json was edited locally; the managed block is preserved."] : [],
    next_action: fresh ? "Install Cursor surfaces." : mcpConflict ? "Review the MCP conflict." : "Nothing to do.",
  };
}

function claudeHealth(): ClaudeRuntimeHealth {
  const fresh = scenario === "fresh";
  const rulesOn = settings.enabled_target_ids.includes("claude_rules");
  const agentsOn = settings.enabled_target_ids.includes("claude_agents");
  const rulesSynced = rulesOn && !fresh && surfaceStates.get("claude_rules") === "current";
  const agentsSynced = agentsOn && !fresh && surfaceStates.get("claude_agents") === "current";
  return {
    off_parts: [["rules", rulesOn], ["agents", agentsOn]].filter(([, on]) => !on).map(([name]) => name as string),
    checked_version: "2.1.353",
    rules_synced: rulesSynced,
    config_dir_override: false,
    agents_synced: agentsSynced,
    skills_synced: !fresh && surfaceStates.get("skills") === "current",
    expected_agent_count: 6,
    installed_agent_count: fresh ? 0 : 5,
    claude_cli_available: true,
    skill_listing: { skills: 34, characters: 8870 },
    summary: !rulesOn || !agentsOn ? `Claude: ${rulesOn ? rulesSynced ? "rules synced" : "rules need sync" : "rules off"}, ${agentsOn ? agentsSynced ? "agents synced" : "agents need sync" : "agents off"}, ${fresh ? "skills missing" : "skills synced"}` : fresh ? "Claude is not set up yet." : "Claude CLI available · agents 5/6 · skills 17/18",
  };
}

/**
 * Copilot, Pi, Kilo, Antigravity and Grok. The CLI differs per harness so every row shows once: Copilot is on PATH, Pi is
 * not found, Kilo is found in nvm, agy is on PATH. `&light=unserved` leaves Copilot and Pi without a skills folder
 * (Codex isolated); Kilo, Antigravity and Grok stay served. Grok can share Claude Code's rules.
 */
function lightHealth(harness: LightAgent): LightRuntimeHealth {
  if (harness === "grok") return grokHealth(lightHealthWithRules(harness));
  return lightHealthWithRules(harness);
}

/** The rules row reports management of the Claude block, not which rules the CLI loaded. */
function grokHealth(base: LightRuntimeHealth): LightRuntimeHealth {
  const shared = settings.enabled_harness_ids.includes("claude") && settings.enabled_target_ids.includes("claude_rules");
  const rules: LightRuntimeHealth["rules"] = {
    status: shared ? "shared" : "none",
    path: "~/.claude/CLAUDE.md",
    refinement_lines: 0,
    user_managed: false,
    conflict_reason: null,
    detail: shared
      ? "Riggverk manages ~/.claude/CLAUDE.md for Claude Code. Grok Build CLI may load it through compatibility. Native rules in ~/.grok/ stay yours."
      : "Riggverk manages no rules for Grok Build CLI. Native rules in ~/.grok/ stay yours.",
  };
  const overall = base.skills.status !== "synced" ? base.skills.status : base.mcp.status !== "off" && base.mcp.status !== "synced" ? base.mcp.status : "synced";
  return {
    ...base,
    rules,
    status: overall,
    warnings: base.warnings.filter(warning => !warning.includes("rules")),
    next_action: overall === "synced" ? "No runtime action needed." : "Run Install or Update on the Grok page.",
  };
}

function lightHealthWithRules(harness: LightAgent): LightRuntimeHealth {
  const unserved = params.get("light") === "unserved" && (harness === "copilot" || harness === "pi");
  const state = scenario === "fresh" ? "not_installed" : (surfaceStates.get("skills") ?? "not_installed");
  const expected = scenario === "empty" ? 0 : skills.length;
  const status = unserved
    ? "unserved"
    : state === "current" ? "synced" : state === "update_available" ? "partial" : state === "conflict" ? "diverged" : "missing";
  const synced = status === "synced" ? expected : status === "partial" ? Math.max(expected - 3, 0) : 0;
  const label = { copilot: "Copilot", pi: "Pi", kilo: "Kilo", antigravity: "Antigravity", grok: "Grok Build CLI" }[harness];
  const rulesSurface = `${harness}_rules` as RulesSurfaceId;
  const rulesState = surfaceStates.get(rulesSurface) ?? "not_installed";
  const rulesFile = rulesFiles.get(rulesSurface);
  const rulesOn = settings.enabled_target_ids.includes(rulesSurface);
  const rulesStatus = !rulesOn
    ? "off"
    : rulesState === "current" ? "synced" : rulesState === "update_available" ? "stale" : rulesState === "conflict" ? "diverged" : "missing";
  const rules: LightRuntimeHealth["rules"] = {
    status: rulesStatus,
    path: SURFACE_PATHS[rulesSurface],
    refinement_lines: rulesFile?.refinement_lines ?? 0,
    user_managed: rulesFile?.user_managed ?? false,
    conflict_reason: rulesFile?.conflict_reason ?? null,
    detail: rulesFile ? rulesDetail(rulesFile, rulesState) : "not installed",
  };
  const rulesWarnings =
    rulesStatus === "off"
      ? []
      : harness === "kilo"
        ? [`Kilo loads one global rules file and ${rules.path} comes first: while it exists Kilo does not read ~/.claude/CLAUDE.md. Move what Kilo should keep from there below the managed block.`]
        : harness === "pi" && rulesFile?.conflict_reason === "masked_by_override"
          ? ["AGENTS.override.md in ~/.pi/agent replaces AGENTS.md, so Pi never reads the managed block. Remove or rename it."]
          : harness === "copilot" && settings.enabled_harness_ids.includes("claude") && settings.enabled_target_ids.includes("claude_rules")
            ? ["VS Code can load both ~/.claude/CLAUDE.md and ~/.copilot/copilot-instructions.md, so the shared base may appear twice there. The Copilot CLI reads only ~/.copilot."]
            : [];
  const cli: LightRuntimeHealth["cli"] =
    harness === "copilot"
      ? { status: "found", version: "1.0.129", source: "path", detail: "Copilot 1.0.129; paths checked with copilot 1.0.129", checked_version: "1.0.129" }
      : harness === "pi"
        ? { status: "missing", version: null, source: null, detail: "pi is not on PATH; Riggverk does not read your shell profile, so start it from a shell where pi runs" }
        : harness === "kilo"
          ? { status: "found", version: "7.10.0", source: "nvm", detail: "Kilo 7.10.0 (found in nvm v24.14.0, not on PATH); paths checked with kilo 7.10.0", checked_version: "7.10.0" }
          : harness === "grok"
            ? { status: "found", version: "0.4.2", source: "path", detail: "Grok 0.4.2" }
            : { status: "found", version: "1.5.18", source: "path", detail: "Antigravity 1.5.18; paths checked with agy 1.5.18", checked_version: "1.5.18" };
  const mcpSurface = `${harness}_mcp` as (typeof LIGHT_MCP_SURFACES)[number];
  const mcpState = surfaceStates.get(mcpSurface) ?? "not_installed";
  const mcpOn = settings.enabled_target_ids.includes(mcpSurface);
  const mcpStatus = !mcpOn
    ? "off"
    : mcpState === "current" ? "synced" : mcpState === "update_available" ? "stale" : mcpState === "conflict" ? "invalid" : "missing";
  const mcp: LightRuntimeHealth["mcp"] = {
    status: mcpStatus,
    path: SURFACE_PATHS[mcpSurface],
    playwright_version: mcpStatus === "synced" || mcpStatus === "stale" ? "0.0.83" : null,
    detail: mcpStatus === "synced" ? "installed and current" : surfaceDetail(mcpSurface, mcpState),
  };
  const mcpWarnings =
    mcpStatus !== "off" && harness === "pi"
      ? ["Pi does not declare the tools of this server to the model until the entry sets exposure (for example \"direct\"); by default they are callable from codemode scripts only."]
      : [];
  const overall = status !== "synced"
    ? status
    : rulesStatus !== "off" && rulesStatus !== "synced" ? rulesStatus : mcpStatus !== "off" && mcpStatus !== "synced" ? mcpStatus : "synced";
  return {
    harness,
    status: overall,
    cli,
    rules,
    mcp,
    skills: {
      status,
      synced,
      expected,
      roots: unserved
        ? []
        : harness === "kilo" || harness === "grok"
          ? ["~/.claude/skills", "~/.agents/skills"]
          : harness === "antigravity"
            ? ["~/.gemini/config/skills"]
            : ["~/.agents/skills"],
    },
    warnings: [
      ...(unserved ? [`No skills are installed for ${label}: it reads ~/.agents/skills, and a customized CODEX_HOME keeps Codex out of that folder.`] : []),
      ...rulesWarnings,
      ...mcpWarnings,
    ],
    next_action: unserved
      ? `Disable Codex or unset CODEX_HOME to install skills for ${label}.`
      : overall === "synced" ? "No runtime action needed." : `Run Install or Update on the ${label} page.`,
  };
}

/* ---- library ---- */

const SKILL_ROWS: Array<[string, string, string, string]> = [
  ["minimal-implementation", "implementation · planning", "implementation", "low"],
  ["implementation-plan", "implementation · planning", "implementation", "low"],
  ["tdd", "implementation · planning", "implementation", "low"],
  ["frontend-design", "frontend", "frontend", "medium"],
  ["browser-qa", "frontend", "frontend", "medium"],
  ["screenshot-review", "frontend", "frontend", "low"],
  ["accessibility-review", "frontend", "frontend", "low"],
  ["diagnose", "workflow · diagnosis", "workflow", "medium"],
  ["release-check", "workflow · diagnosis", "workflow", "medium"],
  ["handoff", "workflow · diagnosis", "workflow", "low"],
  ["context-budget", "workflow · diagnosis", "workflow", "low"],
  ["agent-integrity-audit", "workflow · diagnosis", "review", "medium"],
  ["prototype", "workflow · diagnosis", "workflow", "low"],
  ["security-review", "security · data · domain", "security", "high"],
  ["database-migrations", "security · data · domain", "data", "high"],
  ["current-docs", "security · data · domain", "research", "low"],
  ["zoom-out", "security · data · domain", "research", "low"],
  ["reverse-engineering", "security · data · domain", "docs", "medium"],
  ["retro", "workflow · diagnosis", "workflow", "low"],
  ...["adversarial-implementation", "adversarial-review", "adversarial-test", "grill-me", "orchestrate",
    "pr-modernize", "ci-triage", "delegate", "release-notes", "agents-md", "journey-qa", "review-response", "security-audit", "pr-workflow", "status-report"]
    .map((name): [string, string, string, string] => [name, "workflow", "workflow", "low"]),
];

const skills: SkillSummary[] = scenario === "empty"
  ? []
  : SKILL_ROWS.map(([id, group, category, risk]) => ({
    id,
    name: id,
    description: id === "grill-me" ? "Interview the user to sharpen an idea, plan, or design. Use when explicitly asked to grill them."
      : id === "agent-integrity-audit" ? "Use when explicitly asked to audit an AI agent's changes and verification claims against the user's request."
      : id === "reverse-engineering" ? "Document or compare authorized local artifacts for compatibility on explicit request."
      : `Use the ${id} skill for ${category} work.`,
    path: `skills/${id}/SKILL.md`,
    group,
    category,
    risk,
    targets: [...INSTALL_AGENTS],
    related: ["implementation-plan", "diagnose"].filter(r => r !== id),
  }));

// Skill packs: one pack that loads and routes to its skill in the rules, one whose folder is gone while its skill
// stays installed, and one whose `routing.md` is refused as a whole.
const MINE_ROUTING = ["- Release checklists: `my-checklist`."];
/** Skills disabled in this session (`set_skills_enabled`). */
const disabledSkills = new Set<string>(scenario === "fresh" ? optionalSkills : []);
const selectionRevision = () => JSON.stringify([[...disabledSkills].sort(), packLibrary.choices]);

const packLibrary: PackLibrary = scenario === "empty" || scenario === "fresh"
  ? { folder: "~/.config/riggverk/packs", packs: [], skills: [], ignored: [] }
  : {
    folder: "~/.config/riggverk/packs",
    packs: [
      { name: "mine", state: "ok", reason: "", forgettable: false, routing: MINE_ROUTING, routing_problem: null },
      { name: "old-pack", state: "missing", reason: "the pack folder is gone", forgettable: true, routing: [], routing_problem: null },
      { name: "imported", state: "ok", reason: "", forgettable: false, routing: [], routing_problem: null },
      { name: "team", state: "ok", reason: "", forgettable: false, routing: [], routing_problem: "routing.md is not used: line 2 names a skill that is not an active skill of this pack" },
    ],
    skills: [
      { id: "pack:imported/pdf-tools", name: "pdf-tools", description: "Fill, merge and split PDF files with the bundled scripts.", pack: "imported", state: "active", reason: "", path: "skills/pdf-tools/SKILL.md", privileged: [], provenance: { source: "~/Downloads/pdf-tools", kind: "folder", imported_at: 1761984000, digest: "sha256:5e1f" } },
      { id: "pack:mine/my-checklist", name: "my-checklist", description: "A checklist kept in the pack.", pack: "mine", state: "active", reason: "", path: "skills/my-checklist/SKILL.md" },
      { id: "pack:mine/tdd", name: "tdd", description: "A pack skill named like a bundled one.", pack: "mine", state: "shadowed", reason: "the bundle ships a skill with this name; the bundle's version is used", path: "skills/tdd/SKILL.md", bundled_name: true },
      { id: "pack:old-pack/old-skill", name: "old-skill", description: "", pack: "old-pack", state: "missing", reason: "pack missing", path: "" },
      { id: "pack:team/team-review", name: "team-review", description: "A review checklist the team shares.", pack: "team", state: "active", reason: "", path: "skills/team-review/SKILL.md", privileged: [{ key: "allowed-tools", value: "Bash(git diff *)", note: "grants tool access without asking" }] },
    ],
    ignored: [],
    undo_import: { action: "import", name: "pdf-tools" },
  };

function selectedNames(): string[] {
  const active = packLibrary.skills.filter(s => s.state === "active" && !s.privileged?.length);
  return [...new Set([...skills, ...active].map(s => s.name).filter(name => !disabledSkills.has(name)))];
}

// Saving changes the desired set. Only Apply or Undo changes the files reported by the scan.
let installedNames = scenario === "fresh" || scenario === "empty" ? [] : skills.map(s => s.name);
const skillSnapshots = new Map<string, string[]>();

function skillContent(id: string): string {
  const title = id.split("-").map(w => w[0].toUpperCase() + w.slice(1)).join(" ");
  return [
    "---",
    `name: ${id}`,
    `description: Use for ${id.replace(/-/g, " ")} work. Keep the change small, verifiable and inside existing ownership.`,
    "license: MIT",
    "metadata:",
    "  category: implementation",
    "  risk: low",
    `  targets: ${INSTALL_AGENTS.join(", ")}`,
    "---",
    "",
    `# ${title}`,
    "",
    "Use for code implementation and refactoring. Build the smallest complete, clear, and verifiable solution.",
    "",
    "## Rules",
    "",
    "- Inspect the owning code and existing patterns before editing.",
    "- Extend the current owner; do not create a parallel path.",
    "- Implement only the requested outcome.",
    "- Avoid unrelated cleanup, renaming, formatting, or modernization.",
    "",
    "## Simplification pass",
    "",
    "Before finishing, remove anything unnecessary: new files, helpers, types, state, branches, or config.",
    "",
    "Verify with the narrowest check that can falsify the change. Report what ran, what did not run, and residual risk.",
    "",
  ].join("\n");
}

// Like the backend: bundled docs have their bundle-relative path as id ("curated"), personal docs `custom:<slug>`
// (read from the workspace folder, which the error scenario does not have).
const docStore = new Map<string, DocumentContent>();
if (scenario !== "empty") {
  const docRows: Array<[string, string, string, string]> = [
    ["README.md", "README", "Start", "curated"],
    ["docs/SKILLS.md", "SKILLS", "Reference", "curated"],
    ["docs/TROUBLESHOOTING.md", "TROUBLESHOOTING", "Reference", "curated"],
    ["docs/SECURITY_BASELINE.md", "Security Baseline", "Guides", "curated"],
    ["custom:project-notes", "Project notes", "Context", "custom"],
  ];
  for (const [id, title, section, source] of docRows) {
    const rel = source === "custom" ? `docs/context/${id.slice("custom:".length)}.md` : id;
    docStore.set(id, {
      id,
      title,
      path: rel,
      section,
      source,
      content: `# ${title}\n\nThis is the ${title} document in the mock workspace.\n\n## Section\n\n- First point with \`code\`.\n- Second point.\n\n| Column | Value |\n| --- | --- |\n| rows | ${docStore.size + 3} |\n`,
    });
  }
}

const agentRows: Array<[string, string, string]> = [
  ["verifier.md", "verifier", "Run or inspect non-destructive verification after an implementation."],
  ["inspector.md", "inspector", "Review changed files for bugs, regressions and pattern mismatch."],
  ["sentinel.md", "sentinel", "Review security-sensitive diffs."],
  ["scribe.md", "scribe", "Write README, docs, runbooks and changelogs."],
  ["repo-scout.md", "repo-scout", "Map unfamiliar repository areas before implementation."],
  ["planner.md", "planner", "Design implementation plans."],
];

const agentStore = new Map<string, AgentSourceContent>();
if (scenario !== "empty") {
  for (const [filename, title, summary] of agentRows) {
    agentStore.set(filename, {
      id: filename,
      title,
      path: `agents/${filename}`,
      content: `---\nname: ${title}\ndescription: ${summary}\nmodel: sonnet\n---\n\n# ${title}\n\n${summary}\n\n## Inputs\n\n- Task brief from the caller.\n\n## Output\n\n- Findings with file:line evidence.\n`,
      exists: filename !== "planner.md",
    });
  }
}

function agentMetadata(): AgentMetadataListResponse {
  return {
    agents: [...agentStore.values()].map(agent => ({
      id: agent.id,
      title: agent.title,
      path: agent.path,
      exists: agent.exists,
      metadata: {
        role: agent.title,
        summary: agentRows.find(([filename]) => filename === agent.id)?.[2] ?? "",
        targets: ["codex", "opencode", "claude", "cursor"],
        risk: agent.id === "sentinel.md" ? "high" : "low",
        default_skills: ["minimal-implementation"],
        safe_to_edit_runtime: true,
        notes: [],
      },
    })),
    warnings: scenario === "conflict" ? ["planner.md is referenced by the manifest but missing on disk"] : [],
  };
}

/** The comment policy chosen in this session (`set_comment_policy`). */
let commentPolicyLevel: CommentPolicyLevel = "harness_default";

/** The section each comment policy level adds to the rules, as the backend's `comment_policy` writes it. */
const COMMENT_SECTIONS: Record<CommentPolicyLevel, string> = {
  harness_default: "",
  minimal: "## Code comments\nComment only what the code cannot show: intent, an invariant, a workaround or a contract. Never restate the code, narrate the change or address the reviewer. Comments the language or tooling requires are always allowed: license headers, directives and pragmas, lint suppressions, API docs a public interface requires, `// SAFETY:` on Rust `unsafe`. Keep existing comments unless you remove their code; update any your change makes false. A repository's own comment rules (its AGENTS.md, CLAUDE.md or linters) win.\n",
  off: "## Code comments\nAdd no comments except those the language or tooling requires: license headers, directives and pragmas, lint suppressions, API docs a public interface requires, `// SAFETY:` on Rust `unsafe`. Keep existing comments unless you remove their code; update any your change makes false. A repository's own comment rules (its AGENTS.md, CLAUDE.md or linters) win.\n",
};

/** The answer style chosen in this session (`set_answer_style`). */
let answerStyleLevel: AnswerStyleLevel = "harness_default";

/** The section each answer style level adds to the rules, as the backend's `answer_style` writes it. */
const ANSWER_SECTIONS: Record<AnswerStyleLevel, string> = {
  harness_default: "",
  plain: "## Answer style\nLead with the answer in plain technical language. Use consistent terms and full sentences. Aim for one idea and about 20 words per sentence. Allow occasional longer explanations. Use active voice even in lists, except when the actor is unknown. Say \"I\" for your actions. Number procedures, one action per step. Use lists, tables or code blocks for parallel or copyable material. List fragments are fine. Preserve facts, numbers, paths and caveats. Leave code, commands, identifiers, quoted output and required report headings unchanged. Before showing a risky command or step, write its warning or condition on a separate line above it.\n",
};

/** The agent whose own rules every other rules file gets in this session (`set_own_rules`); null is off. */
let ownRulesSource: OwnRulesSource | null = null;
const OWN_RULES_SOURCES: OwnRulesSource[] = ["claude", "codex", "opencode", "copilot", "pi", "kilo", "antigravity"];
const OWN_RULES_FILES: Record<OwnRulesSource, string> = {
  claude: "~/.claude/CLAUDE.md",
  codex: "~/.codex/AGENTS.md",
  opencode: "~/.config/opencode/AGENTS.md",
  copilot: "~/.copilot/copilot-instructions.md",
  pi: "~/.pi/agent/AGENTS.md",
  kilo: "~/.config/kilo/AGENTS.md",
  antigravity: "~/.gemini/AGENTS.md",
};

/** The decision style chosen in this session (`set_decision_style`). */
let decisionStyleLevel: DecisionStyleLevel = "harness_default";

/** The section each decision style level adds to the rules, as the backend's `decision_style` writes it. */
const DECISION_SECTIONS: Record<DecisionStyleLevel, string> = {
  harness_default: "",
  as_questions: "## Decisions\nAsk each decision only the user can make as a direct question. Use the question tool when available. Give two to four options with one line per outcome, recommendation first. Group independent questions and continue unblocked work. Resolve facts and conventions yourself.\n",
};

/** The bundled base as the Library shows it, composed per read like the backend's. */
function agentTemplate(): DocumentContent {
  const comments = COMMENT_SECTIONS[commentPolicyLevel];
  // The answer style follows the base's Communication section, before the section after it.
  const answers = ANSWER_SECTIONS[answerStyleLevel];
  // The decisions follow the answer style's section, or Communication when there is none.
  const decisions = DECISION_SECTIONS[decisionStyleLevel];
  return {
    id: "agent-template",
    title: "Agent Rules",
    path: "templates/global-agent-rules.md",
    section: "",
    source: "curated",
    content: "# Global Agent Rules\n\n## Priority\nRepository reality overrides assumptions. Explicit user instructions override these defaults.\n\n## Communication\nBe direct, dense, technical, and concise.\n\n"
      + (answers ? `${answers}\n` : "")
      + (decisions ? `${decisions}\n` : "")
      + "## Verification\nNever claim done without evidence.\n"
      // Like the backend: the routing of the packs follows the base (here at its end: the mock base has no routing section).
      + (packLibrary.packs.some(pack => pack.routing?.length)
        ? `\n## Pack skill routing\nRouting from the skill packs in your data folder. Each line names only skills of its own pack.\n${packLibrary.packs.filter(pack => pack.routing?.length).map(pack => `### ${pack.name} pack\n${pack.routing!.join("\n")}\n`).join("")}`
        : "")
      // The comment policy follows the base's Scope section; the mock base has none, so it goes last.
      + (comments ? `\n${comments}` : ""),
  };
}

const configSources: ConfigEditorSourceMeta[] = [
  { id: "base", label: "base", rel_path: "templates/opencode.base.json", helper: "bundled base config" },
  { id: "policy", label: "policy", rel_path: "templates/opencode.policy.json", helper: "local overrides" },
  { id: "snapshot", label: "snapshot", rel_path: "templates/opencode.json", helper: "snapshot written on install" },
];

const configStore = new Map<string, DocumentContent>([
  ["base", { id: "opencode_config:base", title: "base Config", path: "templates/opencode.base.json", section: "", source: "curated", content: "{\n  \"$schema\": \"https://opencode.ai/config.json\",\n  \"autoupdate\": \"notify\"\n}\n" }],
  ["policy", { id: "opencode_config:policy", title: "policy Config", path: "templates/opencode.policy.json", section: "", source: "curated", content: "{\n  \"permission\": { \"bash\": \"ask\", \"edit\": \"allow\" }\n}\n" }],
  ["snapshot", { id: "opencode_config:snapshot", title: "snapshot Config", path: "templates/opencode.json", section: "", source: "curated", content: "{\n  \"permission\": { \"bash\": \"ask\", \"edit\": \"allow\" }\n}\n" }],
]);

// Like the shipped templates: Riggverk sets no model, so the agent's own default applies until the user picks one.
const BUNDLED_MODEL_SELECTION: OpenCodeModelSelection = {
  model: "",
  small_model: "",
  subagent_model: "",
  critic_model: "",
  model_source: "bundled default",
  small_model_source: "bundled default",
  subagent_source: "bundled default",
  critic_source: "bundled default",
};
let modelSelection: OpenCodeModelSelection = BUNDLED_MODEL_SELECTION;
let installedModelSelection: OpenCodeModelSelection = BUNDLED_MODEL_SELECTION;
let opencodeTemplateUpdate = surfaceStates.get("open_code_config") === "update_available";

function opencodeModelDivergedKeys(): string[] {
  const keys = (["model", "small_model"] as const).filter(key => modelSelection[key] !== installedModelSelection[key]) as string[];
  for (const role of ["repo-scout", "inspector", "sentinel", "verifier", "scribe"]) {
    const expected = (role === "inspector" && modelSelection.critic_model) || modelSelection.subagent_model;
    const installed = (role === "inspector" && installedModelSelection.critic_model) || installedModelSelection.subagent_model;
    if (expected !== installed) keys.push(`agent.${role}.model`);
  }
  return keys;
}

function validatedModelId(value: string, optional = false): string {
  const id = value.trim();
  if (optional && !id) return "";
  if (!id.includes("/") || /\s|\p{Cc}/u.test(id) || id.split("/").some(segment => !segment)) {
    throw new Error("invalid model ID: must be in provider/model format");
  }
  return id;
}

/* ---- actions ---- */

function actionResult(action: string, success: boolean, stdout: string, stderr = ""): ActionResult {
  return { success, action, stdout, stderr, exit_code: success ? 0 : 1 };
}

/* ---- apply progress ---- */

const MOCK_SKILLS = ["handoff", "diagnose", "implementation-plan", "release-check"];

/** The files a surface writes, for display: a directory surface lists its files like the backend would. */
function surfaceFiles(surface: SetupSurfaceId): string[] {
  const path = SURFACE_PATHS[surface];
  if (surface.endsWith("_agents")) return agentRows.map(([filename]) => `${path}/${filename}`);
  if (surface.endsWith("_skills")) return MOCK_SKILLS.map(name => `${path}/${name}/SKILL.md`);
  return [path];
}

/**
 * Reports a task the way the backend does: an optional backup pass, then one `apply` event per file (counting the
 * files finished before it), the completed count, and `done`. Paced so the strip shows the values arriving.
 */
async function emitProgress(task: string, files: string[], options: { backup?: boolean } = {}): Promise<void> {
  const total = files.length;
  const report = (phase: ApplyProgress["phase"], done: number, file: string | null) =>
    emit("apply-progress", { task, phase, done, total, file } satisfies ApplyProgress);
  if (options.backup !== false) {
    for (const [index, file] of files.entries()) {
      await report("backup", index, file);
      await delay(45 * progressPace);
    }
  }
  for (const [index, file] of files.entries()) {
    await report("apply", index, file);
    await delay(110 * progressPace);
  }
  await report("apply", total, null);
  await report("done", total, null);
}

/* ---- effective skill loads ---- */

/**
 * Copilot, Pi and Kilo list folders by precedence. Antigravity's CLI-only folder can change the
 * outcome. The mock OpenCode runtime reports 1.x.
 */
const SKILL_READ_FOLDERS: Record<InstallAgent, SkillReadFolder[]> = {
  claude: ["claude"],
  codex: ["agents", "codex_home"],
  opencode: ["claude", "agents", "open_code"],
  cursor: ["cursor", "agents", "claude", "dot_codex"],
  copilot: ["copilot", "agents"],
  pi: ["pi_agent", "agents"],
  kilo: ["kilo", "agents", "claude"],
  antigravity: ["antigravity_app", "antigravity_cli"],
  grok: ["grok", "agents", "claude"],
};

const SKILL_FOLDER_PATHS: Record<SkillReadFolder, string> = {
  claude: "~/.claude/skills",
  agents: "~/.agents/skills",
  codex_home: "~/.codex/skills",
  dot_codex: "~/.codex/skills",
  open_code: "~/.config/opencode/skills",
  cursor: "~/.cursor/skills",
  copilot: "~/.copilot/skills",
  pi_agent: "~/.pi/agent/skills",
  kilo: "~/.kilo/skills",
  antigravity_app: "~/.gemini/config/skills",
  antigravity_cli: "~/.gemini/antigravity-cli/skills",
  antigravity_shared_cli: "~/.gemini/skills",
  antigravity_legacy_ide: "~/.gemini/antigravity/skills",
  grok: "~/.grok/skills",
};

/** The folders skills are installed into for these harnesses (default Codex home), as the backend picks them. */
function installedSkillFolders(enabled: readonly InstallAgent[]): SkillReadFolder[] {
  const on = (harness: InstallAgent) => enabled.includes(harness);
  // Copilot and Pi read ~/.agents/skills only; OpenCode, Cursor, Kilo and Grok are served by it unless Claude is on.
  const agents =
    on("codex") || on("copilot") || on("pi") || ((on("opencode") || on("cursor") || on("kilo") || on("grok")) && !on("claude"));
  return [
    ...(on("claude") ? ["claude" as const] : []),
    ...(agents ? ["agents" as const] : []),
    // The shared fallback cannot serve the IDE. Keep the dedicated install root.
    ...(on("antigravity") ? ["antigravity_app" as const] : []),
  ];
}

/** A 12-digit pseudo hash: equal seeds give equal hashes. */
function fakeHash(seed: string): string {
  let h = 5381;
  for (const ch of seed) h = (h * 33 + ch.charCodeAt(0)) % 0xffffffffffff;
  return h.toString(16).padStart(12, "0");
}

type NamedCopy = SkillCopy & { name: string };

/** Copies the conflict scenario adds to the installed ones: an older app copy of `tdd` and two of the user's own skill. */
function extraSkillCopies(): NamedCopy[] {
  if (scenario !== "conflict") return [];
  const own = (folder: SkillReadFolder): NamedCopy => ({
    name: "my-deploy", folder, path: `${SKILL_FOLDER_PATHS[folder]}/my-deploy`, hash: fakeHash(`my-deploy-${folder}`), owner: "foreign", current: false,
  });
  return [
    { name: "tdd", folder: "codex_home", path: "~/.codex/skills/tdd", hash: fakeHash("tdd-older"), owner: "aw", current: false },
    own("agents"),
    own("codex_home"),
  ];
}

function isAntigravitySurfaceFolder(folder: SkillReadFolder): boolean {
  return folder === "antigravity_cli" || folder === "antigravity_shared_cli" || folder === "antigravity_legacy_ide";
}

function skillFlags(harness: InstallAgent, copies: readonly SkillCopy[], major: number | null): SkillLoadFlag[] {
  if (copies.length < 2) return [];
  if (copies.some(copy => copy.owner === "foreign")) return ["foreign_copy"];
  if (harness === "codex") return ["plain_mention_ambiguous"];
  if (harness === "cursor") return ["possible_duplicate"];
  if (harness === "opencode" || harness === "grok") {
    if (copies.every(copy => copy.hash === copies[0].hash)) return ["duplicate_identical"];
    if (harness === "grok") return ["precedence_unknown"];
    return [major === 2 ? "shadowed_by_folder_order" : major === 1 ? "winner_nondeterministic" : "precedence_unknown"];
  }
  if (harness === "antigravity" && copies.some(copy => isAntigravitySurfaceFolder(copy.folder)) && copies.some(copy => copy.hash !== copies[0].hash)) return ["precedence_unknown"];
  if (isLightAgent(harness)) return [copies.every(copy => copy.hash === copies[0].hash) ? "duplicate_identical" : "shadowed_by_folder_order"];
  return [];
}

/** The copy that is loaded: the only one, or the first of a harness that ranks its folders (copies are in folder order). */
function skillWinner(harness: InstallAgent, copies: readonly SkillCopy[], major: number | null): number | null {
  if (harness === "antigravity" && copies.some(copy => isAntigravitySurfaceFolder(copy.folder))) return null;
  if (copies.length === 1) return 0;
  const ranked = (isLightAgent(harness) && harness !== "grok") || (harness === "opencode" && major === 2);
  return ranked && copies.length > 1 && copies[0].folder !== copies[1].folder ? 0 : null;
}

function effectiveSkillLoads(major: number | null): EffectiveSkillLoads {
  const enabled = settings.enabled_harness_ids;
  const installed = installedNames.length ? installedSkillFolders(enabled) : [];
  const extras = extraSkillCopies();
  const harnesses = enabled.map(harness => {
    const reads: SkillReadFolder[] = harness === "antigravity"
      ? [...SKILL_READ_FOLDERS[harness], "agents", "antigravity_shared_cli", "antigravity_legacy_ide"]
      : harness === "grok" ? [...SKILL_READ_FOLDERS[harness], "cursor"]
      : harness === "opencode" && major === 2 ? ["open_code", "agents", "claude"] : SKILL_READ_FOLDERS[harness];
    const byName = new Map<string, SkillCopy[]>();
    // A copy is listed once however many folders lead to it: the literal ~/.codex/skills is Codex's folder too.
    const seen = new Set<string>();
    for (const folder of reads) {
      const found: NamedCopy[] = [
        ...installed.filter(root => root === folder).flatMap(root => installedNames.map((name): NamedCopy => ({
          name, folder: root, path: `${SKILL_FOLDER_PATHS[root]}/${name}`, hash: fakeHash(name), owner: "aw", current: true,
        }))),
        ...extras.filter(copy => copy.folder === folder || (folder === "dot_codex" && copy.folder === "codex_home")),
      ];
      for (const { name, ...copy } of found) {
        if (seen.has(copy.path)) continue;
        seen.add(copy.path);
        byName.set(name, [...(byName.get(name) ?? []), { ...copy, folder }]);
      }
    }
    const loaded: SkillLoad[] = [...byName]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([name, copies]) => {
        const flags = skillFlags(harness, copies, major);
        if (disabledSkills.has(name)) flags.push("disabled");
        return { name, copies, winner: skillWinner(harness, copies, major), flags };
      });
    return {
      harness,
      folders: reads.map(folder => ({ folder, path: SKILL_FOLDER_PATHS[folder], exists: installed.includes(folder) || extras.some(copy => copy.folder === folder) })),
      skills: loaded,
    };
  });
  const foreign = new Map<string, { harnesses: InstallAgent[]; copies: SkillCopy[] }>();
  for (const { harness, skills: loaded } of harnesses) {
    for (const skill of loaded.filter(candidate => candidate.flags.includes("foreign_copy"))) {
      const entry = foreign.get(skill.name) ?? { harnesses: [], copies: [] };
      entry.harnesses.push(harness);
      entry.copies.push(...skill.copies.filter(copy => !entry.copies.some(known => known.path === copy.path)));
      foreign.set(skill.name, entry);
    }
  }
  return { harnesses, foreign_duplicates: [...foreign].map(([name, entry]) => ({ name, ...entry })) };
}

/* ---- dispatcher ---- */

type Args = Record<string, unknown> | undefined;

function arg<T>(args: Args, key: string): T {
  return (args ?? {})[key] as T;
}

/** Stand-in for the backend's content digest of an editable doc or personal skill. */
function textRevision(content: string): string {
  let hash = 5381;
  for (let i = 0; i < content.length; i++) hash = ((hash * 33) ^ content.charCodeAt(i)) >>> 0;
  return `mock-text-${content.length}-${hash}`;
}

/** Like the backend: a save that names the revision it loaded is refused once the file changed since. */
function requireTextRevision(expected: string | null | undefined, current: string): void {
  if (expected != null && expected !== textRevision(current)) {
    throw new Error("the file changed on disk since it was opened: reload it");
  }
}

// Callers prefix their own label ("Status error: …"), so the message carries none.
function workspaceIsValid(): boolean {
  return scenario !== "error";
}

/** Like the backend: personal docs live in the workspace folder, so they need a valid one; bundled docs do not. */
function requireWorkspaceForPersonalDoc(id: string): void {
  if (id.startsWith("custom:") && !workspaceIsValid()) throw new Error("invalid workspace path: not a valid workspace");
}

/**
 * The security posture of a harness. `default`: nothing risky; `conflict`: bypass mode on in Claude, approvals off in
 * Codex, the sandbox off in Cursor; `fresh`: no config file; `error`: the call fails.
 */
function posture(harness: InstallAgent): SecurityPosture {
  const file = {
    claude: "~/.claude/settings.json",
    codex: "~/.codex/config.toml",
    opencode: "opencode.json",
    cursor: "~/.cursor/sandbox.json",
    kilo: "kilo.jsonc",
    copilot: "",
    pi: "",
    antigravity: "",
    grok: "",
  }[harness];
  const state = scenario === "fresh" ? "missing" : "read";
  const risky = scenario === "conflict";
  const finding = (code: SecurityPosture["findings"][number]["code"], level: SecurityPosture["findings"][number]["level"], count: number | null = null) => ({
    code,
    level,
    file: null,
    count,
  });
  const configOnly = finding("config_only", "not_covered");
  switch (harness) {
    case "claude":
      return {
        harness,
        sources: [{ file, state }],
        findings: [
          risky ? finding("claude_bypass_default", "risky") : finding("claude_bypass_available", "advice"),
          finding("claude_sandbox_off", "advice"),
          finding("claude_env_read_open", "advice"),
          configOnly,
        ],
      };
    case "codex":
      return {
        harness,
        sources: [{ file, state }],
        findings: [
          finding("codex_sandbox_workspace", "enforced"),
          risky ? finding("codex_approvals_never", "risky") : finding("codex_approvals_on_request", "enforced"),
          configOnly,
        ],
      };
    case "opencode":
      return {
        harness,
        sources: [{ file, state }],
        findings: [finding("opencode_deny_rules", "enforced", 6), configOnly],
      };
    case "cursor":
      return {
        harness,
        sources: [{ file, state }],
        findings: [...(risky ? [finding("cursor_sandbox_off", "risky")] : []), finding("cursor_run_mode", "not_covered"), configOnly],
      };
    case "kilo":
      return { harness, sources: [{ file, state }], findings: [finding("kilo_no_rules", "advice"), configOnly] };
    case "copilot":
      return { harness, sources: [], findings: [finding("copilot_not_covered", "not_covered")] };
    case "pi":
      return { harness, sources: [], findings: [finding("pi_not_covered", "not_covered")] };
    case "antigravity":
      return { harness, sources: [], findings: [finding("antigravity_not_covered", "not_covered")] };
    case "grok":
      return { harness, sources: [], findings: [finding("grok_not_covered", "not_covered")] };
  }
}

function unavailable(): never {
  throw new Error("workspace invalid (mock error scenario)");
}

async function handle(cmd: string, args: Args): Promise<unknown> {
  // Like the backend: `open_doc` opens personal docs only; bundled items are read-only and never opened.
  if (cmd === "open_doc" && !arg<string>(args, "id").startsWith("custom:")) {
    throw new Error(`${arg<string>(args, "id")} is bundled with the app and read-only here`);
  }
  // Like the backend: `open_rules_file` opens the rules file of an enabled harness when there is one.
  if (cmd === "open_rules_file") {
    const surface = arg<RulesSurfaceId>(args, "surface");
    if (enabledRulesFile(surface).layout === "absent") throw new Error("no file yet: install rules from the harness page first");
  }
  if (cmd === "open_doc" || cmd === "open_rules_file" || cmd === "open_backups_folder" || cmd === "open_default_workspace_folder") {
    await delay(100);
    return actionResult(cmd, true, "");
  }
  switch (cmd) {
    // Updates are off unless `?mock=update`; the mock never downloads anything.
    case "get_app_update_info":
      return { configured: scenario === "update", current_version: APP_VERSION };
    case "check_app_update":
      if (scenario !== "update") return { status: "skipped" };
      // Like the backend: the automatic check at startup runs only when the settings say "daily".
      if (arg<boolean>(args, "automatic") && settings.update_check !== "daily") return { status: "skipped" };
      await delay(300);
      return {
        status: "available",
        version: MOCK_UPDATE_VERSION,
        current_version: APP_VERSION,
        notes: "## New\n\n- Show the update review before anything is downloaded (#181)\n\n## Fixes\n\n- Keep the close guard in front of a restart (#182)",
        date: null,
        app_path: "/Applications/Riggverk.app",
        blocked: null,
      };
    case "install_app_update":
      // Like the backend: only the version the user reviewed is installed.
      if (arg<string>(args, "version") !== MOCK_UPDATE_VERSION) throw new Error("The version on offer is not the one you reviewed. Check for updates again.");
      await delay(600);
      throw new Error("The mock backend does not install updates.");
    case "get_settings":
      return { settings, load_warning: scenario === "error" ? "settings.json had an unknown key `theme`; it was ignored." : null } satisfies GetSettingsResponse;
    case "update_settings": {
      const next = arg<AppSettings>(args, "settings");
      const expected = arg<number>(args, "expectedRevision");
      if (expected !== (settings.revision ?? 0)) throw new Error("settings revision conflict");
      settings = { ...next, revision: (settings.revision ?? 0) + 1 };
      return settings;
    }
    case "reset_active_workspace_path":
      settings = { ...settings, workspace_path: null, revision: (settings.revision ?? 0) + 1 };
      return settings;
    case "get_agent_targets":
      return TARGETS;
    case "get_workspace_diagnostics":
      return diagnostics();
    case "get_installation_overview":
      await delay(120);
      return scenario === "error" ? unavailable() : arg<SetupSurfaceId[][]>(args, "groups").map(group => installationStatus(gateRetiring(group)));
    case "get_installation_status":
      await delay(120);
      return scenario === "error" ? unavailable() : installationStatus(gateRetiring(arg<SetupSurfaceId[]>(args, "surfaces")));
    case "preview_setup":
      await delay(200);
      return previewSetup(gateRetiring(arg<SetupSurfaceId[]>(args, "surfaces")));
    case "apply_setup": {
      const surfaces = gateRetiring(arg<SetupSurfaceId[]>(args, "surfaces"));
      checkSetupPreview(surfaces, arg<string | null>(args, "planFingerprint"), arg<string | null>(args, "previewToken"));
      const pending = surfaces.filter(surface => ["not_installed", "update_available"].includes(surfaceStates.get(surface) ?? ""));
      await emitProgress("apply_setup", pending.flatMap(surfaceFiles));
      return applyPlan(surfaces);
    }
    case "preview_rules_diff":
      await delay(150);
      return mockRulesDiff(arg<RulesSurfaceId>(args, "surface"), (arg<RulesDiffMode | undefined>(args, "mode")) ?? "update");
    case "preview_rules_conversion":
      await delay(200);
      return mockRulesConversion(arg<RulesSurfaceId>(args, "surface"));
    case "apply_rules_conversion":
      await emitProgress("apply_rules_conversion", [SURFACE_PATHS[arg<RulesSurfaceId>(args, "surface")]]);
      return applyRulesConversion(arg<RulesSurfaceId>(args, "surface"), arg<string | null>(args, "planFingerprint"), arg<string | null>(args, "previewToken"));
    case "set_rules_user_managed":
      await delay(100);
      setRulesUserManaged(arg<RulesSurfaceId>(args, "surface"), arg<boolean>(args, "userManaged"));
      return null;
    case "set_codex_config_kept":
      await delay(100);
      // Like the backend: keeping needs the values the user reviewed.
      if (arg<boolean>(args, "kept") && !arg<unknown[] | null | undefined>(args, "expected")) throw new Error("review the Codex config values before keeping them");
      setCodexConfigKept(arg<boolean>(args, "kept"));
      return null;
    case "preview_codex_config_defaults":
      await delay(200);
      return mockCodexDefaults();
    case "apply_codex_config_defaults":
      await emitProgress("apply_codex_config_defaults", ["~/.codex/config.toml"]);
      return applyCodexDefaults(arg<string | null>(args, "planFingerprint"), arg<string | null>(args, "previewToken"));
    case "preview_file_diff":
      await delay(150);
      return mockFileDiff(arg<FilesSurfaceId>(args, "surface"), arg<string>(args, "unit"));
    case "set_files_kept":
      await delay(100);
      setFilesKept(arg<FilesSurfaceId>(args, "surface"), arg<string[]>(args, "units"), arg<boolean>(args, "kept"));
      return null;
    case "preview_take_bundled":
      await delay(200);
      return mockTakeBundled(arg<FilesSurfaceId>(args, "surface"), arg<string[]>(args, "units"));
    case "apply_take_bundled": {
      const surface = arg<FilesSurfaceId>(args, "surface");
      const unit = (fileUnits.get(surface) ?? []).find(candidate => candidate.key === arg<string[]>(args, "units")[0]);
      await emitProgress(
        "apply_take_bundled",
        (unit?.files ?? []).map(file => `${unit?.folder ?? ""}/${file.rel}`),
      );
      return applyTakeBundled(surface, arg<string[]>(args, "units"), arg<string | null>(args, "planFingerprint"), arg<string | null>(args, "previewToken"));
    }
    case "rollback_setup_transaction": {
      const dryRun = arg<boolean>(args, "dryRun");
      const id = arg<string>(args, "transactionId");
      if (dryRun) await delay(400);
      else await emitProgress("rollback_setup_transaction", ["~/.claude/CLAUDE.md", "~/.claude/agents/verifier.md"], { backup: false });
      const historyUndo = id !== lastTransactionId && historyLog.some(entry => entry.transaction_id === id && entry.undoable);
      if (historyUndo) {
        // A run from the history (the Overview's and History's Undo): the dry run lists what would be restored.
        const restored = historyLog.find(entry => entry.transaction_id === id)!.changes.map(change => change.path);
        if (!dryRun) markHistoryUndone(id);
        return { success: true, transaction_id: id, applied: dryRun ? restored : [], failed: [], rolled_back: dryRun ? [] : restored, manual_steps: [], message: dryRun ? `Dry run: would restore ${restored.length} artifact(s); 0 already restored; 0 conflicted` : `restored ${restored.length} files` } satisfies SetupResult;
      }
      if (!lastTransactionId || id !== lastTransactionId) {
        return { success: false, transaction_id: id, applied: [], failed: [id], rolled_back: [], manual_steps: [], message: `transaction ${id} not found` } satisfies SetupResult;
      }
      // What the run wrote, from its history entry; the older fixed pair for a run the history does not list.
      const recorded = historyLog.find(entry => entry.transaction_id === id)?.changes.map(change => change.path);
      const restored = recorded?.length ? recorded : ["~/.claude/CLAUDE.md", "~/.claude/agents/verifier.md"];
      if (!dryRun) {
        const snapshot = rulesSnapshots.get(id);
        const replaced = takeBundledSnapshots.get(id);
        const resetKeys = codexDefaultsSnapshots.get(id);
        if (resetKeys) {
          // Your values are back, and the choice to keep them is not, like the backend.
          codexConfigKeys = { kept: codexConfigKeys.kept, differing: resetKeys };
          surfaceStates.set("codex_config", "conflict");
          codexDefaultsSnapshots.delete(id);
        } else if (replaced) {
          // Your files are back; the choice to keep them is not, like the backend.
          const units = fileUnits.get(replaced.surface) ?? [];
          fileUnits.set(replaced.surface, [...units, { ...replaced.unit, state: "conflict", files: replaced.unit.files.map(file => ({ ...file, state: "conflict", bundle_changed: false })) }]);
          if (replaced.surface === "skills") surfaceStates.set("skills", "conflict");
          takeBundledSnapshots.delete(id);
        } else if (snapshot) {
          for (const [surface, file, state] of snapshot) {
            rulesFiles.set(surface, file);
            surfaceStates.set(surface, state);
          }
          rulesSnapshots.delete(id);
        } else if (installSnapshots.has(id)) {
          // An install run: put back exactly the surfaces it changed.
          for (const [surface, state] of installSnapshots.get(id)!) surfaceStates.set(surface, state);
          for (const [surface, file] of installRulesSnapshots.get(id) ?? []) rulesFiles.set(surface, file);
          installSnapshots.delete(id);
          installedNames = skillSnapshots.get(id) ?? installedNames;
          skillSnapshots.delete(id);
          installRulesSnapshots.delete(id);
        } else {
          for (const surface of ["claude_rules", "claude_agents", "skills"] as SetupSurfaceId[]) surfaceStates.set(surface, "update_available");
        }
        markHistoryUndone(id);
        lastTransactionId = null;
      }
      // Like the backend: a dry run lists what would be restored under `applied`; a real run under `rolled_back`.
      return { success: true, transaction_id: id, applied: dryRun ? restored : [], failed: [], rolled_back: dryRun ? [] : restored, manual_steps: [], message: dryRun ? `Dry run: would restore ${restored.length} artifact(s); 0 already restored; 0 conflicted` : `restored ${restored.length} files` } satisfies SetupResult;
    }
    case "preview_uninstall":
      await delay(200);
      uninstallPreview = scenario === "fresh" ? null : { fingerprint: "uninstall-fp-1", token: "uninstall-tok-1" };
      return {
        removable: [{ label: "claude rules", path: "~/.claude/CLAUDE.md" }, { label: "codex agents", path: "~/.codex/agents" }],
        preserved: [],
        merged: [{ label: "opencode config", path: "~/.config/opencode/opencode.json" }],
        // The Playwright entry of Cursor's file goes; the user's other servers stay.
        edited: [
          { label: "Grok Build desktop Playwright configuration", path: "~/.cursor/mcp.json", details: ["~ mcp.json mcpServers.playwright (removed)"] },
        ],
        summary: "2 removable, 0 preserved, 1 merged, 1 edited",
        plan_fingerprint: uninstallPreview?.fingerprint ?? null,
        preview_token: uninstallPreview?.token ?? null,
      } satisfies UninstallPlanView;
    case "apply_uninstall": {
      const fingerprint = arg<string | null>(args, "planFingerprint");
      const token = arg<string | null>(args, "previewToken");
      if (!fingerprint) throw new Error("Plan fingerprint required. Re-run preview before applying.");
      if (!token) throw new Error("Preview token required. Re-run preview before applying.");
      if (!uninstallPreview || uninstallPreview.fingerprint !== fingerprint) {
        throw new Error("Plan fingerprint mismatch: state changed after preview. Re-run preview before applying.");
      }
      if (uninstallPreview.token !== token) throw new Error("Preview token expired or already used. Re-run preview before applying.");
      uninstallPreview = null;
      await emitProgress("apply_uninstall", ["~/.claude/CLAUDE.md", "~/.codex/agents/verifier.toml", "~/.codex/agents/inspector.toml"]);
      for (const surface of ALL_SURFACES) surfaceStates.set(surface, "not_installed");
      installedNames = [];
      lastTransactionId = "2026-10-06T09-00-00Z-u001";
      return { success: true, transaction_id: lastTransactionId, applied: ["~/.claude/CLAUDE.md", "~/.codex/agents"], failed: [], rolled_back: [], manual_steps: [], message: "uninstalled 2 · preserved 1 · merged 1" } satisfies SetupResult;
    }
    case "list_backups":
      return backups;
    case "list_setup_history":
      return setupHistory(arg<number | null>(args, "limit") ?? 20);
    case "get_backup_details":
      return backupDetails(arg<string>(args, "runId"));
    case "get_codex_runtime_health":
      return codexHealth();
    case "get_opencode_runtime_health":
      return opencodeHealth();
    case "get_cursor_profile_health":
      return scenario === "error" ? unavailable() : cursorHealth();
    case "get_claude_runtime_health":
      return claudeHealth();
    case "get_light_runtime_health":
      await delay(150);
      return lightHealth(arg<LightAgent>(args, "harness"));
    case "get_security_posture":
      await delay(100);
      return scenario === "error" ? unavailable() : posture(arg<InstallAgent>(args, "harness"));
    case "get_security_posture_overview": {
      await delay(100);
      if (scenario === "error") return unavailable();
      const harnesses = arg<InstallAgent[]>(args, "harnesses") ?? [];
      return harnesses.map(harness => posture(harness));
    }
    case "list_skills":
      return skills;
    case "list_pack_skills":
      return packLibrary;
    case "forget_pack": {
      const name = arg<string>(args, "name");
      packLibrary.packs = packLibrary.packs.filter(pack => pack.name !== name);
      packLibrary.skills = packLibrary.skills.filter(skill => skill.pack !== name);
      return 1;
    }
    case "prefer_pack_skill": {
      const name = arg<string>(args, "name");
      const pack = arg<string | null>(args, "pack");
      for (const skill of packLibrary.skills) {
        if (skill.name !== name || !skill.bundled_name) continue;
        const chosen = pack !== null && skill.pack === pack;
        skill.state = chosen ? "active" : "shadowed";
        skill.reason = chosen ? "" : "the bundle ships a skill with this name; the bundle's version is used";
      }
      packLibrary.choices = (packLibrary.choices ?? []).filter(choice => choice.name !== name);
      if (pack !== null) packLibrary.choices.push({ name, pack, in_use: true });
      if (pack !== null) disabledSkills.delete(name);
      return null;
    }
    case "list_skill_choices": {
      const includeNamedBy = arg<boolean | null | undefined>(args, "includeNamedBy") ?? true;
      return {
        disabled: [...disabledSkills].sort().map(name => ({
          name,
          source: skills.some(s => s.name === name) ? "bundle" : packLibrary.skills.some(s => s.name === name && s.state === "active") ? `pack:${packLibrary.skills.find(s => s.name === name)!.pack}` : "unknown",
          installed: installedNames.includes(name),
        })),
        selection_revision: selectionRevision(),
        destinations: Object.fromEntries(settings.enabled_harness_ids.map(agent => [
          agent, installedSkillFolders(settings.enabled_harness_ids).filter(folder => SKILL_READ_FOLDERS[agent].includes(folder)).map(folder => SKILL_FOLDER_PATHS[folder]),
        ])),
        named_by: includeNamedBy ? { diagnose: ["ci-triage"], tdd: ["adversarial-test", "adversarial-implementation"], orchestrate: ["delegate"] } : {},
        problem: null,
      } satisfies SkillChoices;
    }
    case "get_own_rules":
      return {
        source: ownRulesSource,
        from: ownRulesSource ? OWN_RULES_FILES[ownRulesSource] : null,
        lines: ownRulesSource ? 4 : 0,
        problem: null,
        sources: OWN_RULES_SOURCES,
      } satisfies OwnRulesChoice;
    case "set_own_rules": {
      const source = (args?.source ?? null) as OwnRulesSource | null;
      if (source !== null && !OWN_RULES_SOURCES.includes(source)) throw new Error(`${String(source)} has no rules file to copy from`);
      ownRulesSource = source;
      return null;
    }
    case "get_comment_policy":
      return { level: commentPolicyLevel, problem: null } satisfies CommentPolicyChoice;
    case "set_comment_policy": {
      const level = arg<CommentPolicyLevel>(args, "level");
      if (!Object.prototype.hasOwnProperty.call(COMMENT_SECTIONS, level)) throw new Error(`unknown comment policy: ${String(level)}`);
      commentPolicyLevel = level;
      return null;
    }
    case "get_answer_style":
      return { level: answerStyleLevel, problem: null } satisfies AnswerStyleChoice;
    case "set_answer_style": {
      const level = arg<AnswerStyleLevel>(args, "level");
      if (!Object.prototype.hasOwnProperty.call(ANSWER_SECTIONS, level)) throw new Error(`unknown answer style: ${String(level)}`);
      answerStyleLevel = level;
      return null;
    }
    case "get_decision_style":
      return { level: decisionStyleLevel, problem: null } satisfies DecisionStyleChoice;
    case "set_decision_style": {
      const level = arg<DecisionStyleLevel>(args, "level");
      if (!Object.prototype.hasOwnProperty.call(DECISION_SECTIONS, level)) throw new Error(`unknown decision style: ${String(level)}`);
      decisionStyleLevel = level;
      return null;
    }
    case "set_bundled_selection": {
      if (arg<string>(args, "revision") !== selectionRevision()) throw new Error("Skill choices changed");
      for (const name of arg<string[]>(args, "enable")) disabledSkills.delete(name);
      for (const name of arg<string[]>(args, "disable")) disabledSkills.add(name);
      if (surfaceStates.get("skills") === "current") surfaceStates.set("skills", "update_available");
      return null;
    }
    case "set_skills_enabled": {
      for (const name of arg<string[]>(args, "names")) {
        if (arg<boolean>(args, "enabled")) disabledSkills.delete(name);
        else disabledSkills.add(name);
      }
      return null;
    }
    case "get_project_health": {
      const path = arg<string>(args, "path");
      const working = arg<string | undefined>(args, "workingDir") ?? "";
      const folders = ["", ...working.split("/").filter(Boolean).map((_, i, parts) => parts.slice(0, i + 1).join("/"))];
      await delay(110);
      if (!path || path.includes("missing") || working.includes("missing")) throw new Error("Cannot inspect folder");
      if (path.includes("empty")) return { folders, rules: [], skills: [], matches: [], skipped: [], more_matches: false };
      const match = { left_path: "AGENTS.md", right_path: "CLAUDE.md" };
      return {
        folders,
        rules: [
          { path: "AGENTS.md", characters: 2120, bytes: 2140, lines: 38, imports_agents: false },
          { path: "CLAUDE.md", characters: 831, bytes: 834, lines: 16, imports_agents: false },
          { path: ".claude/rules/style.md", characters: 355, bytes: 355, lines: 7, imports_agents: false },
          ...(working ? [
            { path: working + "/AGENTS.md", characters: 270, bytes: 270, lines: 6, imports_agents: false },
            { path: working + "/AGENTS.override.md", characters: 144, bytes: 144, lines: 3, imports_agents: false },
          ] : []),
        ].map(rule => ({ ...rule, nonempty: true })),
        skills: [
          { path: ".agents/skills/diagnose/SKILL.md", name: "diagnose", characters: 142 },
          { path: ".claude/skills/check-build/SKILL.md", name: "check-build", characters: 96 },
          ...(working ? [{ path: working + "/.agents/skills/diagnose/SKILL.md", name: "diagnose", characters: 72 }] : []),
        ],
        matches: [{ ...match, left: 7, right: 3, opposite: false }, { ...match, left: 14, right: 9, opposite: true },
          ...(working ? [{ ...match, right_path: working + "/AGENTS.override.md", left: 14, right: 2, opposite: true }] : [])],
        skipped: path.includes("partial") ? [".agents/rules"] : [], more_matches: false,
      };
    }
    case "get_skill_definitions":
      return { builtin: 9, additional: 0, revision: 0, verification_available: false };
    case "preview_skill_definitions":
      if (!arg<string>(args, "document")) throw new Error("Missing definition list.");
      throw new Error("Signature verification requires the desktop app.");
    case "apply_skill_definitions":
      if (!arg<string>(args, "document") || !arg<string>(args, "token")) throw new Error("Missing definition review.");
      throw new Error("Signature verification requires the desktop app.");
    case "get_skill_security":
      await delay(240);
      return scenario === "error" ? unavailable() : {
        skipped: 0,
        copies: [
          { path: "~/.agents/skills/diagnose", matches_bundle: true, blocked: false, different: false, incomplete: false, findings: [] },
          { path: "~/.claude/skills/git-context", matches_bundle: false, blocked: false, different: false, incomplete: false, findings: ["Script or executable · scripts/collect.sh"] },
        ],
      };
    case "get_effective_skill_loads":
      await delay(120);
      return scenario === "error" ? unavailable() : effectiveSkillLoads(arg<number | null>(args, "opencodeMajor"));
    case "read_skill": {
      const id = arg<string>(args, "id");
      const packSkill = packLibrary.skills.find(s => s.id === id);
      if (packSkill) return { id, title: packSkill.name, path: packSkill.path, section: `pack:${packSkill.pack}`, source: "pack", content: `# ${packSkill.name}\n\n${packSkill.description || packSkill.reason}\n` } satisfies DocumentContent;
      const skill = skills.find(s => s.id === id);
      if (!skill) throw new Error(`skill ${id} not found`);
      return { id, title: skill.name, path: skill.path, section: "workspace", source: "curated", content: skillContent(id) } satisfies DocumentContent;
    }
    case "list_docs":
      // Like the backend: bundled docs show their bundle-relative path and need no workspace; personal docs
      // show their path in the workspace folder and exist only while it is valid.
      return [...docStore.values()]
        .filter(doc => doc.source !== "custom" || workspaceIsValid())
        .map(({ id, title, path, section, source }) => ({ id, title, path: source === "custom" ? `${WORKSPACE}/${path}` : path, section, source })) satisfies DocSummary[];
    case "read_doc": {
      const id = arg<string>(args, "id");
      requireWorkspaceForPersonalDoc(id);
      const doc = docStore.get(id);
      if (!doc) throw new Error("doc not found");
      return doc.source === "custom" ? { ...doc, revision: textRevision(doc.content) } : doc;
    }
    case "save_doc": {
      const id = arg<string>(args, "id");
      // Like the backend: only personal docs are written.
      if (!id.startsWith("custom:")) throw new Error(`${id} is bundled with the app and read-only here`);
      requireWorkspaceForPersonalDoc(id);
      const doc = docStore.get(id);
      if (!doc) throw new Error("doc not found");
      requireTextRevision(arg<string | null | undefined>(args, "expectedRevision"), doc.content);
      docStore.set(doc.id, { ...doc, content: arg<string>(args, "content") });
      return actionResult("save_doc", true, "saved with backup");
    }
    case "create_doc": {
      const slug = arg<string>(args, "slug");
      const title = arg<string>(args, "title");
      requireWorkspaceForPersonalDoc(`custom:${slug}`);
      const doc: DocumentContent = { id: `custom:${slug}`, title, path: `docs/context/${slug}.md`, section: "Context", source: "custom", content: arg<string | null | undefined>(args, "content") ?? (title ? `# ${title}\n` : "") };
      if (docStore.has(doc.id)) throw new Error(`doc already exists: ${doc.id}`);
      docStore.set(doc.id, doc);
      return doc;
    }
    case "list_agent_metadata":
      return agentMetadata();
    case "read_agent_source": {
      const agent = agentStore.get(arg<string>(args, "filename"));
      if (!agent) throw new Error("agent not found");
      return agent;
    }
    case "read_agent_template":
      return agentTemplate();
    case "list_rules_files":
      return RULES_SURFACES.filter(rulesSurfaceEnabled).map(rulesFileSummary) satisfies RulesFileSummary[];
    case "read_rules_file":
      return rulesFileContent(arg<RulesSurfaceId>(args, "surface"));
    case "save_rules_refinements":
      await delay(150);
      return saveRulesRefinements(arg<RulesSurfaceId>(args, "surface"), arg<string>(args, "content"), arg<string>(args, "expectedRevision"));
    case "read_config_template": {
      const targetId = arg<string>(args, "targetId");
      const target = TARGETS.find(t => t.id === targetId);
      return { id: `config-template:${targetId}`, title: `${targetId}.json`, path: target?.source_rel ?? targetId, section: "", source: "curated", content: configStore.get("base")!.content } satisfies DocumentContent;
    }
    case "list_opencode_config_editor_sources":
      return configSources;
    case "read_opencode_config_source": {
      const source = configStore.get(arg<string>(args, "sourceType"));
      if (!source) throw new Error("config source not found");
      return source;
    }
    case "read_opencode_model_selection":
      return modelSelection;
    case "list_available_opencode_models":
      return { models: ["anthropic/claude-sonnet-4-5", "anthropic/claude-haiku-4-5", "anthropic/claude-opus-4-1", "openai/gpt-5"], warning: scenario === "error" ? "opencode models: provider list unavailable" : null } satisfies ListAvailableModelsResult;
    case "update_opencode_model_selection": {
      const subagent = validatedModelId(arg<string | null>(args, "subagentModel") ?? "", true);
      const critic = validatedModelId(arg<string | null>(args, "criticModel") ?? "", true);
      // Like the backend: a value equal to the bundled default is not an override.
      const model = validatedModelId(arg<string>(args, "model") ?? "", true);
      const small = validatedModelId(arg<string>(args, "smallModel") ?? "", true);
      modelSelection = {
        model,
        small_model: small,
        subagent_model: subagent,
        critic_model: critic,
        model_source: model === BUNDLED_MODEL_SELECTION.model ? "bundled default" : "override",
        small_model_source: small === BUNDLED_MODEL_SELECTION.small_model ? "bundled default" : "override",
        subagent_source: subagent ? "override" : "bundled default",
        critic_source: critic ? "override" : "bundled default",
      };
      if (opencodeModelDivergedKeys().length) surfaceStates.set("open_code_config", "update_available");
      return `Model selection saved. Run Install/Update to apply model=${modelSelection.model}.`;
    }
    case "reset_opencode_model_selection":
      modelSelection = BUNDLED_MODEL_SELECTION;
      if (opencodeModelDivergedKeys().length) surfaceStates.set("open_code_config", "update_available");
      return "Model override removed. Run Install/Update to apply the bundled defaults.";
    default:
      throw new Error(`mock backend: unhandled command "${cmd}"`);
  }
}

mockIPC((cmd, args) => handle(cmd, args as Args), { shouldMockEvents: true });

function setupHistory(limit: number): SetupHistoryEntry[] {
  if (!Number.isInteger(limit) || limit < 0 || limit > 0xffffffff) {
    throw new Error("limit must be an unsigned 32-bit integer");
  }
  return historyLog.slice(0, limit).map(entry => structuredClone(entry));
}

/** Like the backend, Undo goes to the newest completed run only; undoing it hands the offer to the next completed one. */
function markHistoryUndone(transactionId: string): void {
  const entry = historyLog.find(item => item.transaction_id === transactionId);
  if (!entry) return;
  entry.status = "rolled_back";
  entry.undoable = false;
  entry.is_newest_completed = false;
  entry.changes = entry.changes.map(change => ({ ...change, restored: true }));
  const next = historyLog.find(item => item.status === "applied");
  if (next) {
    next.is_newest_completed = true;
    next.undoable = true;
  }
}

const historyLog: SetupHistoryEntry[] = scenario === "fresh" || scenario === "empty" ? [] : [
    {
      transaction_id: "1792663200000000000",
      created_at: "1792663200000000000", finished_at: "1792663202000000000",
      status: "applied", surfaces: ["claude_rules", "skills"], harnesses: ["claude"],
      changes: [
        { surface: "claude_rules", kind: "update", path: "~/.claude/CLAUDE.md", applied: true, restored: false },
        { surface: "skills", kind: "create", path: "~/.claude/skills/diagnose/SKILL.md", applied: true, restored: false },
      ],
      operation_counts: { create: 1, update: 1, remove: 0 }, backup_files: 1,
      is_newest_completed: true, undoable: true,
      receipt: { synced: ["codex_rules", "open_code_config"], left_for_you: [{ surface: "cursor_agents", reason: "conflict" }] },
    },
    {
      transaction_id: "1792576800000000000",
      created_at: "1792576800000000000", finished_at: "1792576803000000000",
      status: "rolled_back", surfaces: ["open_code_config"], harnesses: ["opencode"],
      changes: [{ surface: "open_code_config", kind: "update", path: "~/.config/opencode/opencode.json", applied: true, restored: true }],
      operation_counts: { create: 0, update: 1, remove: 0 }, backup_files: 1,
      is_newest_completed: false, undoable: false,
      receipt: { synced: ["claude_rules"], left_for_you: [{ surface: "cursor_mcp", reason: "manual" }] },
    },
    {
      transaction_id: "1792490400000000000",
      created_at: "1792490400000000000", finished_at: null,
      status: "applied", surfaces: ["codex_rules"], harnesses: ["codex"],
      changes: [{ surface: "codex_rules", kind: "create", path: "~/.codex/AGENTS.md", applied: true, restored: false }],
      operation_counts: { create: 1, update: 0, remove: 0 }, backup_files: 0,
      is_newest_completed: false, undoable: false, receipt: null,
    },
  ];

// Report as a Tauri host so the shell lays out exactly as in the app (traffic-light reserve).
(globalThis as { isTauri?: boolean }).isTauri = true;

console.info(`[mock backend] scenario=${scenario} appearance=${appearance}`);

// Append personal pack support, then register the extended dispatcher for browser-only IPC.
const personalPackDocuments = new Map<string, DocumentContent>();

function validPersonalSkillName(name: string): boolean {
  return name.match(/^[a-z0-9][a-z0-9-]{0,63}$/)?.[0] === name;
}

const VALID_SKILL_AGENTS: readonly string[] = INSTALL_AGENTS;
/** Keys the backend reads from `metadata:` (spec layout) or the top level (older layout); `metadata` wins. */
const RIGGVERK_METADATA_KEYS = ["category", "risk", "targets", "related"];

/** `key: value` lines of a block mapping whose keys start at column 0, one level of quotes removed. */
function mappingFields(lines: string[]): Map<string, string> {
  const fields = new Map<string, string>();
  for (const line of lines) {
    const match = /^([^\s#-][^:]*):(.*)$/.exec(line);
    if (match) fields.set(match[1].trim(), match[2].trim().replace(/^(["'])(.*)\1$/, "$2"));
  }
  return fields;
}

/** The refusals of the backend's `check_skill_text`, in its words: a save that would break the skill is refused. */
function checkPersonalSkillText(content: string, name: string): void {
  const lines = content.split(/\r?\n/);
  if (lines[0]?.trimEnd() !== "---") throw new Error("The frontmatter cannot be read: missing frontmatter opening delimiter.");
  const end = lines.findIndex((line, index) => index > 0 && line.trimEnd() === "---");
  if (end < 0) throw new Error("The frontmatter cannot be read: missing frontmatter closing delimiter.");
  const frontmatter = lines.slice(1, end);
  const fields = mappingFields(frontmatter);
  const start = frontmatter.findIndex(line => line.trimEnd() === "metadata:");
  if (start >= 0) {
    const block: string[] = [];
    for (const line of frontmatter.slice(start + 1)) {
      if (line.trim() && !/^\s/.test(line)) break;
      block.push(line);
    }
    const indent = Math.min(...block.filter(line => line.trim()).map(line => line.length - line.trimStart().length));
    const metadata = mappingFields(block.map(line => line.slice(Number.isFinite(indent) ? indent : 0)));
    for (const key of RIGGVERK_METADATA_KEYS) {
      const value = metadata.get(key);
      if (value) fields.set(key, value);
    }
  }
  if ((fields.get("name") || name) !== name) throw new Error(`The name in the frontmatter must stay ${name}.`);
  if (!fields.get("description")) throw new Error("The description in the frontmatter cannot be empty.");
  const targets = (fields.get("targets") ?? "")
    .replace(/^\[|\]$/g, "")
    .split(",")
    .map(target => target.trim().replace(/^["']|["']$/g, ""))
    .filter(Boolean);
  // A pack skill without `targets` is for every harness; a target it names must exist.
  if (targets.some(target => !VALID_SKILL_AGENTS.includes(target))) {
    throw new Error(`The targets in the frontmatter must list harnesses from: ${VALID_SKILL_AGENTS.join(", ")}.`);
  }
}

// ---- Skill import ----
// Like the backend's shape, from canned sources: a path ending in `skills-repo` is a folder of skills, a path ending in
// an imported skill's name is that skill imported again (an update with a diff), any other full path one new skill.

const IMPORTED_TEXT = new Map<string, string>([[
  "pdf-tools",
  "---\nname: pdf-tools\ndescription: Fill, merge and split PDF files with the bundled scripts.\nlicense: Apache-2.0\n---\n# PDF tools\n\nRun `scripts/fill.py <form.pdf>` to fill a form.\n",
]]);

function specSkill(name: string, description: string, body: string, extra = ""): string {
  return `---\nname: ${name}\ndescription: ${description}\n${extra}---\n${body}`;
}

function mockCandidate(key: string, source: string, name: string, skillMd: string, more: Partial<ImportCandidate> = {}): ImportCandidate {
  return {
    key,
    kind: "folder",
    source,
    name,
    description: /description: (.*)/.exec(skillMd)?.[1] ?? "",
    license: /license: (.*)/.exec(skillMd)?.[1] ?? "",
    compatibility: "",
    files: [{ path: "SKILL.md", size: new TextEncoder().encode(skillMd).length, executable: false, binary: false, problem: null }],
    omitted: [],
    flags: [],
    problems: [],
    skill_md: skillMd,
    digest: `sha256:${key}${name.length}`,
    status: "new",
    collision: null,
    changes: [],
    ...more,
  };
}

const SHELL_FLAGS: ImportFlag[] = [
  { kind: "unicode", label: "hidden Unicode", detail: "1 invisible character (zero-width, soft hyphen, variation selector and the like) on lines 9" },
  { kind: "shell", label: "! commands", detail: "line 8: Current branch: !`git branch --show-current` · runs shell commands when the skill loads" },
  { kind: "key", label: "allowed-tools", detail: "Bash(git *) · grants tool access without asking" },
  { kind: "executable", label: "scripts and executables", detail: "scripts/collect.sh; an agent may run them. The app never does. The executable bit is kept: owner-only (0700) in the pack, executable when installed into agent skill folders" },
];

function mockImportPreview(paths: string[]): SkillImportPreview {
  const problems: string[] = [];
  const candidates: ImportCandidate[] = [];
  for (const raw of paths) {
    const path = raw.trim().replace(/\/+$/, "");
    if (!path.startsWith("/") && !path.startsWith("~/")) {
      problems.push(`${raw}: give a full path (starting with / or ~/)`);
      continue;
    }
    const shown = path.replace(/^\/Users\/[^/]+/, "~");
    const base = shown.split("/").pop() ?? "";
    if (base === "skills-repo") {
      const key = () => String(candidates.length);
      candidates.push(mockCandidate(key(), `${shown}/skills/changelog-writer`, "changelog-writer", specSkill("changelog-writer", "Use for writing a changelog section from merged pull requests.", "# Changelog writer\n\nRead the merged pull requests since the last tag and group them.\n", "license: MIT\n"), { kind: "collection" }));
      candidates.push(mockCandidate(key(), `${shown}/skills/tdd`, "tdd", specSkill("tdd", "A test-first loop from the community.", "# TDD\n"), { kind: "collection", collision: "bundled" }));
      candidates.push(mockCandidate(key(), `${shown}/skills/git-context`, "git-context", specSkill("git-context", "Use for answers that need the repository's current branch and status.", "# Git context\n\nCurrent branch: !`git branch --show-current`\nStatus\u200b first.\n", "allowed-tools: Bash(git *)\n"), {
        kind: "collection",
        flags: SHELL_FLAGS,
        files: [
          { path: "SKILL.md", size: 214, executable: false, binary: false, problem: null },
          { path: "scripts/collect.sh", size: 88, executable: true, binary: false, problem: null },
        ],
        omitted: [".github"],
      }));
      candidates.push(mockCandidate(key(), `${shown}/skills/Notes_Helper`, "Notes_Helper", "", {
        kind: "collection",
        status: "refused",
        files: [
          { path: "SKILL.md", size: 120, executable: false, binary: false, problem: null },
          { path: "my notes.md", size: 40, executable: false, binary: false, problem: "the installer cannot use this name" },
        ],
        problems: ["my notes.md: a name the installer cannot use (ASCII letters, digits, dot, dash and underscore)"],
        digest: "",
      }));
      continue;
    }
    const existing = IMPORTED_TEXT.get(base);
    if (existing !== undefined && packLibrary.skills.some(skill => skill.id === `pack:imported/${base}`)) {
      const after = existing.replace("to fill a form.", "to fill a form, or `scripts/merge.py a.pdf b.pdf` to merge two.");
      candidates.push(mockCandidate(String(candidates.length), shown, base, after, {
        status: "update",
        changes: [
          { path: "SKILL.md", change: "changed", before: existing, after },
          { path: "scripts/merge.py", change: "added", before: null, after: "import sys\n\nprint(sys.argv)\n" },
        ],
        flags: [{ kind: "executable", label: "scripts and executables", detail: "scripts/fill.py, scripts/merge.py; an agent may run them. The app never does. The executable bit is kept: owner-only (0700) in the pack, executable when installed into agent skill folders" }],
      }));
      continue;
    }
    const name = base.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "") || "my-skill";
    candidates.push(mockCandidate(String(candidates.length), shown, name, specSkill(name, `Use for ${name.replace(/-/g, " ")} work.`, `# ${name}\n\nFollow the steps below.\n`, "license: MIT\n")));
  }
  const importable = candidates.some(candidate => candidate.problems.length === 0 && (candidate.status === "new" || candidate.status === "update"));
  const token = importable ? `mock-import-${++importSeq}` : null;
  if (token) stagedImports.set(token, candidates);
  return { token, candidates, problems, folder: "~/.config/riggverk/packs/imported/skills" };
}

let importSeq = 0;
const stagedImports = new Map<string, ImportCandidate[]>();
/** What Undo import takes back, newest last: the entry it replaced or removed. */
const importUndo: { action: "import" | "replace" | "remove"; name: string; previous: PackSkillEntry | null; text: string | null; routing?: string[] }[] = [];

function refreshUndo(): void {
  const last = importUndo[importUndo.length - 1];
  packLibrary.undo_import = last ? { action: last.action, name: last.name } : null;
}

function ensureImportedPack(): void {
  if (!packLibrary.packs.some(pack => pack.name === "imported")) {
    packLibrary.packs.push({ name: "imported", state: "ok", reason: "", forgettable: false, routing: [], routing_problem: null });
    packLibrary.packs.sort((a, b) => a.name.localeCompare(b.name));
  }
}

function putImported(entry: PackSkillEntry): void {
  packLibrary.skills = [...packLibrary.skills.filter(skill => skill.id !== entry.id), entry].sort((a, b) => a.id.localeCompare(b.id));
}

/** Sets (or with null removes) the app's own routing line of an imported skill, as `set_imported_skill_routing` does. */
function setMockRouting(name: string, when: string | null): void {
  if (when !== null && whenProblem(when, name)) throw new Error("invalid routing description");
  ensureImportedPack();
  const pack = packLibrary.packs.find(p => p.name === "imported")!;
  const lines = pack.routing ?? [];
  const index = lines.findIndex(line => ownWhen([line], name) !== null);
  const kept = lines.filter(line => ownWhen([line], name) === null);
  if (when !== null) kept.splice(index < 0 ? kept.length : index, 0, routingLine(when, name));
  pack.routing = kept;
}

function mockCommitImport(token: string, selection: string[], renames: Record<string, string>, routing: Record<string, string | null>): SkillImportResult {
  const staged = stagedImports.get(token);
  stagedImports.delete(token);
  if (!staged) throw new Error("invalid or expired preview token");
  const result: SkillImportResult = { imported: [], updated: [] };
  for (const key of selection) {
    const candidate = staged.find(c => c.key === key);
    if (!candidate || candidate.problems.length > 0) throw new Error("a picked skill is not in the preview");
    const name = renames[key] ?? candidate.name;
    // Like the backend: a bundled name is kept, and the import stays behind the bundled skill until "Use mine…".
    const bundledName = skills.some(skill => skill.name === name);
    if (bundledName && routing[key] != null) throw new Error(`${name} stays behind the bundled ${name} until you pick Use mine… on its row; give it a Use when line after that`);
    const other = packLibrary.skills.find(skill => skill.name === name && skill.pack !== "imported");
    if (other) throw new Error(`pack:${other.pack} already has a skill named ${name}; remove or rename it there first`);
    ensureImportedPack();
    const id = `pack:imported/${name}`;
    const previous = packLibrary.skills.find(skill => skill.id === id) ?? null;
    importUndo.push({ action: previous ? "replace" : "import", name, previous, text: IMPORTED_TEXT.get(name) ?? null });
    const text = name === candidate.name ? candidate.skill_md : candidate.skill_md.replace(/^name: .*$/m, `name: ${name}`);
    IMPORTED_TEXT.set(name, text);
    putImported({
      id, name, description: candidate.description, pack: "imported", path: `skills/${name}/SKILL.md`,
      ...(bundledName
        ? { state: "shadowed" as const, reason: "the bundle ships a skill with this name; the bundle's version is used", bundled_name: true }
        : { state: "active" as const, reason: "" }),
      privileged: candidate.flags.filter(flag => flag.kind === "key" || flag.kind === "shell").map(flag => {
        const [value, note] = flag.detail.split(" · ");
        return { key: flag.kind === "shell" ? "!" : flag.label, value: value ?? "", note: note ?? "" };
      }),
      provenance: { source: candidate.source, kind: candidate.kind, imported_at: Math.floor(Date.now() / 1000), digest: candidate.digest },
    });
    if (Object.prototype.hasOwnProperty.call(routing, key)) setMockRouting(name, routing[key] ?? null);
    (previous ? result.updated : result.imported).push(name);
  }
  refreshUndo();
  return result;
}

async function handleSkillImport(cmd: string, args: Args): Promise<unknown> {
  switch (cmd) {
    case "preview_github_skill_import": {
      await delay(350);
      const url = arg<string>(args, "url");
      const match = /^https:\/\/github\.com\/([a-z0-9_-]+\/[a-z0-9_.-]+)(?:\/tree\/[a-z0-9_.-]+\/(?:skills\/)?([a-z0-9_-]+))?\/?$/i.exec(url);
      if (!match) throw new Error("Use a public GitHub repository or skill folder URL.");
      const name = match[2] ?? "review-helper";
      const result = mockImportPreview([`~/Downloads/${name}`]);
      for (const candidate of result.candidates) {
        candidate.kind = "github";
        candidate.source = `https://github.com/${match[1]}/tree/${"a".repeat(40)}/skills/${name}`;
      }
      return result;
    }
    case "preview_skill_import":
      if (!workspaceIsValid()) return unavailable();
      await delay(350);
      return mockImportPreview(arg<string[]>(args, "paths"));
    case "commit_skill_import":
      await delay(250);
      return mockCommitImport(arg<string>(args, "token"), arg<string[]>(args, "selection"), arg<Record<string, string>>(args, "renames") ?? {}, arg<Record<string, string | null>>(args, "routing") ?? {});
    case "set_imported_skill_routing": {
      const name = arg<string>(args, "name");
      if (!packLibrary.skills.some(skill => skill.id === `pack:imported/${name}`)) throw new Error(`no imported skill is named ${name}`);
      const when = arg<string | null>(args, "when");
      setMockRouting(name, when);
      return when !== null ? `Routing for ${name} saved; the next Update adds it to your rules files` : `Routing for ${name} removed; the next Update takes it out of your rules files`;
    }
    case "remove_imported_skill": {
      const name = arg<string>(args, "name");
      const entry = packLibrary.skills.find(skill => skill.id === `pack:imported/${name}`);
      if (!entry) throw new Error(`no imported skill is named ${name}`);
      const pack = packLibrary.packs.find(p => p.name === "imported");
      const routing = (pack?.routing ?? []).filter(line => line.includes(`\`${name}\``));
      if (pack) pack.routing = (pack.routing ?? []).filter(line => !line.includes(`\`${name}\``));
      importUndo.push({ action: "remove", name, previous: entry, text: IMPORTED_TEXT.get(name) ?? null, routing });
      packLibrary.skills = packLibrary.skills.filter(skill => skill !== entry);
      refreshUndo();
      return `${name} removed from pack:imported, with a backup; the next Update removes the installed copies`;
    }
    case "undo_last_import": {
      const last = importUndo.pop();
      if (!last) throw new Error("there is no import to undo");
      const id = `pack:imported/${last.name}`;
      packLibrary.skills = packLibrary.skills.filter(skill => skill.id !== id);
      const pack = packLibrary.packs.find(p => p.name === "imported");
      if (pack && last.action === "import") pack.routing = (pack.routing ?? []).filter(line => !line.includes(`\`${last.name}\``));
      if (pack && last.action === "remove") pack.routing = [...(pack.routing ?? []), ...(last.routing ?? [])];
      if (last.previous) putImported(last.previous);
      if (last.text !== null) IMPORTED_TEXT.set(last.name, last.text);
      refreshUndo();
      return last.action === "import" ? `import of ${last.name} undone, with a backup` : `${last.name} is back in pack:imported`;
    }
    case "read_skill": {
      const id = arg<string>(args, "id");
      const name = id.startsWith("pack:imported/") ? id.slice("pack:imported/".length) : "";
      const text = IMPORTED_TEXT.get(name);
      const entry = packLibrary.skills.find(skill => skill.id === id);
      if (entry && text !== undefined) return { id, title: name, path: entry.path, section: "pack:imported", source: "pack", content: text } satisfies DocumentContent;
      return undefined;
    }
  }
  return undefined;
}

async function handlePersonalPackWrites(cmd: string, args: Args): Promise<unknown> {
  const imported = await handleSkillImport(cmd, args);
  if (imported !== undefined) return imported;
  if (cmd === "copy_skill_to_pack") {
    if (!workspaceIsValid()) return unavailable();
    const name = arg<string>(args, "name");
    const newName = arg<string>(args, "newName");
    if (!validPersonalSkillName(newName)) throw new Error("invalid skill name");
    // Like the backend: a bundled skill's name, or an active imported skill's id.
    const importedName = name.startsWith("pack:imported/") ? name.slice("pack:imported/".length) : null;
    const importedEntry = importedName === null ? undefined : packLibrary.skills.find(skill => skill.id === name && skill.state === "active");
    if (importedName !== null && !importedEntry) throw new Error("source must be an active imported skill");
    const source = importedEntry ? { id: importedEntry.name, description: importedEntry.description } : skills.find(skill => skill.name === name);
    if (!source) throw new Error("source must be a bundled skill name");
    if (skills.some(skill => skill.name === newName)) throw new Error("this name belongs to a bundled skill");
    if (packLibrary.skills.some(skill => skill.name === newName)) throw new Error("a pack already has a skill with this name");
    if (packLibrary.packs.some(pack => pack.state === "refused")) throw new Error("cannot check skill name collisions while a pack is refused");
    const id = `pack:personal/${newName}`;
    const path = `skills/${newName}/SKILL.md`;
    if (!packLibrary.packs.some(pack => pack.name === "personal")) {
      packLibrary.packs.push({ name: "personal", state: "ok", reason: "", forgettable: false, routing: [], routing_problem: null });
    }
    packLibrary.skills.push({ id, name: newName, description: source.description, pack: "personal", state: "active", reason: "", path });
    const sourceContent = importedName !== null ? IMPORTED_TEXT.get(importedName) ?? skillContent(source.id) : skillContent(source.id);
    const frontmatterEnd = sourceContent.indexOf("\n---", 4);
    const content = sourceContent.slice(0, frontmatterEnd).replace(/^name:.*$/m, `name: ${newName}`) + sourceContent.slice(frontmatterEnd);
    personalPackDocuments.set(id, { id, title: newName, path, section: "pack:personal", source: "pack", content });
    return { id, name: newName, pack: "personal", path: `${packLibrary.folder}/personal/${path}` } satisfies import("../types").PackSkillCopy;
  }
  if (cmd === "save_pack_skill") {
    if (!workspaceIsValid()) return unavailable();
    const id = arg<string>(args, "id");
    const name = id.startsWith("pack:personal/") ? id.slice("pack:personal/".length) : "";
    if (!validPersonalSkillName(name)) throw new Error("only personal pack skill ids can be saved");
    const content = arg<string>(args, "content");
    if (new TextEncoder().encode(content).length > 512 * 1024) throw new Error("content exceeds 512 KB limit");
    const pack = packLibrary.packs.find(pack => pack.name === "personal");
    const skill = packLibrary.skills.find(skill => skill.id === id && skill.pack === "personal" && skill.state === "active");
    if (pack?.state !== "ok" || !skill) throw new Error("personal skill does not exist or is not active");
    checkPersonalSkillText(content, name);
    const previous = personalPackDocuments.get(id);
    if (previous) requireTextRevision(arg<string | null | undefined>(args, "expectedRevision"), previous.content);
    personalPackDocuments.set(id, { id, title: name, path: skill.path, section: "pack:personal", source: "pack", content });
    return actionResult("save_pack_skill", true, previous?.content === content ? "unchanged" : "saved with backup");
  }
  if (cmd === "read_skill") {
    const id = arg<string>(args, "id");
    const skill = packLibrary.skills.find(skill => skill.id === id);
    const personal = personalPackDocuments.get(id);
    if (skill && personal) return { ...personal, revision: textRevision(personal.content) };
  }
  return handle(cmd, args);
}

mockIPC((cmd, args) => handlePersonalPackWrites(cmd, args as Args), { shouldMockEvents: true });
