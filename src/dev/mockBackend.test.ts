import { invoke } from "@tauri-apps/api/core";
import { beforeAll, describe, expect, it, vi } from "vitest";
import type { ActionResult } from "../components/TerminalOutput";
import type {
  AgentTargetMeta,
  AppSettings,
  AnswerStyleChoice,
  CodexConfigDefaultsPreview,
  CommentPolicyChoice,
  DecisionStyleChoice,
  DocSummary,
  DocumentContent,
  EffectiveSkillLoads,
  FileDiffView,
  InstallationStatus,
  LightRuntimeHealth,
  OpenCodeModelSelection,
  OpenCodeRuntimeHealth,
  PackLibrary,
  RulesConversionPreview,
  RulesDiffView,
  RulesFileContent,
  RulesFileSummary,
  SetupHistoryEntry,
  SetupPlan,
  SetupResult,
  SkillImportPreview,
  SkillImportResult,
  SkillSummary,
  TakeBundledPreview,
  WorkspaceDiagnostics,
} from "../types";

/**
 * The browser-only mock backend stands in for the Tauri commands when the app is opened with `?mock=<scenario>`,
 * and the visual QA of the light harnesses' rules rows depends on it. It installs itself on import.
 */
beforeAll(async () => {
  vi.resetModules();
  window.history.replaceState(null, "", "/?mock=conflict");
  await import("./mockBackend");
});

const LIGHT_RULES = ["copilot_rules", "pi_rules", "kilo_rules", "antigravity_rules"] as const;

it("uses the detected OpenCode version for duplicate priority like the native scan", async () => {
  for (const major of [null, 1, 2]) {
    const scan = await invoke<EffectiveSkillLoads>("get_effective_skill_loads", { opencodeMajor: major });
    const skill = scan.harnesses.find(h => h.harness === "opencode")!.skills.find(s => s.name === "diagnose")!;
    expect(skill.winner).toBe(major === 2 ? 0 : null);
    expect(skill.copies[0].folder).toBe(major === 2 ? "agents" : "claude");
  }
});

describe("mock backend: disabled runtime targets", () => {
  it("reports disabled parts without a false runtime fault", async () => {
    const { settings } = await invoke<{ settings: AppSettings }>("get_settings");
    const disabled = new Set(["codex_rules", "codex_agents", "codex_config", "opencode_rules", "opencode_agents", "opencode_config", "cursor_setup", "claude_rules", "claude_agents"]);
    const saved = await invoke<AppSettings>("update_settings", { settings: { ...settings, enabled_target_ids: settings.enabled_target_ids.filter(id => !disabled.has(id)) }, expectedRevision: settings.revision });
    try {
      expect(await invoke("get_codex_runtime_health")).toMatchObject({ off_parts: ["rules", "agents", "config"], rules_status: "off", agents_status: "off", config_status: "off" });
      expect(await invoke("get_opencode_runtime_health")).toMatchObject({ off_parts: ["rules", "agents", "config"], status: "off", config_status: "off", tui_status: "off" });
      expect(await invoke("get_cursor_profile_health")).toMatchObject({ off_parts: ["agents", "mcp"], global_agents_status: "off", mcp_status: "off" });
      expect(await invoke("get_claude_runtime_health")).toMatchObject({ off_parts: ["rules", "agents"], rules_synced: false, agents_synced: false });
    } finally {
      await invoke("update_settings", { settings, expectedRevision: saved.revision });
    }
  });
});

describe("mock backend: the light harnesses' rules files", () => {
  it("lists a rules target per light harness, on by default, and counts them in the diagnostics", async () => {
    const targets = await invoke<AgentTargetMeta[]>("get_agent_targets");
    expect(targets.filter(target => LIGHT_RULES.includes(target.id as (typeof LIGHT_RULES)[number]))).toEqual([
      { id: "copilot_rules", label: "copilot rules", harness: "copilot", kind: "rules", target_rel: ".copilot/copilot-instructions.md", source_rel: "templates/sync/copilot-rules.md" },
      { id: "pi_rules", label: "pi rules", harness: "pi", kind: "rules", target_rel: ".pi/agent/AGENTS.md", source_rel: "templates/sync/pi-rules.md" },
      { id: "kilo_rules", label: "kilo rules", harness: "kilo", kind: "rules", target_rel: ".config/kilo/AGENTS.md", source_rel: "templates/sync/kilo-rules.md" },
      { id: "antigravity_rules", label: "antigravity rules", harness: "antigravity", kind: "rules", target_rel: ".gemini/AGENTS.md", source_rel: "templates/sync/antigravity-rules.md" },
    ]);
    const { settings } = await invoke<{ settings: { enabled_target_ids: string[]; enabled_harness_ids: string[] } }>("get_settings");
    for (const id of LIGHT_RULES) expect(settings.enabled_target_ids).toContain(id);
    expect(settings.enabled_harness_ids).not.toContain("pi");
    const diagnostics = await invoke<WorkspaceDiagnostics>("get_workspace_diagnostics");
    expect(diagnostics.total_rule_targets).toBe(targets.filter(target => target.kind === "rules").length);
    expect(diagnostics.total_config_targets).toBe(targets.filter(target => target.kind === "config").length);
  });

  it("reports an absent, a masked and an outdated rules file in the conflict scenario", async () => {
    const status = await invoke<InstallationStatus>("get_installation_status", { surfaces: [...LIGHT_RULES] });
    const by = Object.fromEntries(status.surfaces.map(row => [row.surface, row]));
    expect(by.copilot_rules).toMatchObject({ state: "not_installed", rules: { layout: "absent" } });
    expect(by.pi_rules).toMatchObject({
      state: "conflict",
      rules: { conflict_reason: "masked_by_override" },
      detail: "an override file in the same folder masks this file, left as is",
    });
    expect(by.kilo_rules).toMatchObject({ state: "update_available" });
    expect(by.antigravity_rules).toMatchObject({
      state: "conflict",
      rules: { conflict_reason: "exceeds_harness_limit" },
      detail: "the file would pass the size limit of the harness, nothing written",
    });
  });

  it("refuses to convert a file that would pass Antigravity's size limit", async () => {
    const preview = await invoke<RulesConversionPreview>("preview_rules_conversion", { surface: "antigravity_rules" });
    expect(preview.applicable).toBe(false);
    expect(preview.reason).toContain("size limit");
  });

  it("refuses to convert a masked file and says why", async () => {
    const preview = await invoke<RulesConversionPreview>("preview_rules_conversion", { surface: "pi_rules" });
    expect(preview.applicable).toBe(false);
    expect(preview.reason).toContain("masks");
    expect(preview.preview_token).toBeNull();
    const diff = await invoke<RulesDiffView>("preview_rules_diff", { surface: "pi_rules", mode: "update" });
    expect(diff.applicable).toBe(false);
  });

  it("plans a new Copilot file as a create at its own path", async () => {
    const plan = await invoke<SetupPlan>("preview_setup", { surfaces: ["copilot_rules"] });
    expect(plan.operations).toHaveLength(1);
    expect(plan.operations[0]).toMatchObject({ surface: "copilot_rules", kind: "create" });
    expect(plan.operations[0]!.summary).toContain("~/.copilot/copilot-instructions.md");
  });

  it("gives the health a rules row and the warnings the backend gives", async () => {
    const pi = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "pi" });
    expect(pi.rules).toMatchObject({ status: "diverged", path: "~/.pi/agent/AGENTS.md", conflict_reason: "masked_by_override" });
    expect(pi.status).toBe("diverged");
    expect(pi.warnings.some(warning => warning.includes("AGENTS.override.md"))).toBe(true);

    const kilo = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "kilo" });
    expect(kilo.rules).toMatchObject({ status: "stale", path: "~/.config/kilo/AGENTS.md" });
    expect(kilo.warnings.some(warning => warning.includes("~/.claude/CLAUDE.md"))).toBe(true);

    const copilot = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "copilot" });
    expect(copilot.rules).toMatchObject({ status: "missing", path: "~/.copilot/copilot-instructions.md" });
    // Claude's rules are managed in the mock, so the VS Code note shows.
    expect(copilot.warnings.some(warning => warning.includes("VS Code"))).toBe(true);
  });
});

describe("mock backend: the light harnesses' Playwright MCP entries", () => {
  it("lists an MCP target per light harness, on by default except the ones of Kilo, Antigravity and Grok", async () => {
    const targets = await invoke<AgentTargetMeta[]>("get_agent_targets");
    expect(targets.filter(target => target.kind === "mcp")).toEqual([
      { id: "copilot_mcp", label: "copilot mcp", harness: "copilot", kind: "mcp", target_rel: ".copilot/mcp-config.json", source_rel: "templates/mcp/copilot.playwright.json" },
      { id: "pi_mcp", label: "pi mcp", harness: "pi", kind: "mcp", target_rel: ".pi/agent/mcp.json", source_rel: "templates/mcp/pi.playwright.json" },
      { id: "kilo_mcp", label: "kilo mcp", harness: "kilo", kind: "mcp", target_rel: ".config/kilo/kilo.jsonc", source_rel: "templates/mcp/kilo.playwright.json" },
      { id: "antigravity_mcp", label: "antigravity mcp", harness: "antigravity", kind: "mcp", target_rel: ".gemini/config/mcp_config.json", source_rel: "templates/mcp/antigravity.playwright.json" },
      { id: "grok_mcp", label: "grok build cli mcp", harness: "grok", kind: "mcp", target_rel: ".grok/config.toml", source_rel: "templates/mcp/grok.playwright.json" },
    ]);
    const { settings } = await invoke<{ settings: { enabled_target_ids: string[] } }>("get_settings");
    expect(settings.enabled_target_ids).toContain("copilot_mcp");
    expect(settings.enabled_target_ids).toContain("pi_mcp");
    expect(settings.enabled_target_ids).not.toContain("kilo_mcp");
    expect(settings.enabled_target_ids).not.toContain("antigravity_mcp");
    expect(settings.enabled_target_ids).not.toContain("grok_mcp");
  });

  it("reports a file the app does not edit, with its reason, in the conflict scenario", async () => {
    const status = await invoke<InstallationStatus>("get_installation_status", { surfaces: ["copilot_mcp", "pi_mcp", "kilo_mcp"] });
    const by = Object.fromEntries(status.surfaces.map(row => [row.surface, row]));
    expect(by.copilot_mcp).toMatchObject({ state: "not_installed" });
    expect(by.pi_mcp).toMatchObject({ state: "conflict", detail: "the file has comments; the app edits strict JSON only and writes nothing" });
    expect(by.kilo_mcp).toMatchObject({ state: "update_available" });
  });

  it("gives the health an MCP row, the Pi exposure note and a verdict that follows it", async () => {
    const pi = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "pi" });
    expect(pi.mcp).toMatchObject({ status: "invalid", path: "~/.pi/agent/mcp.json", playwright_version: null });
    expect(pi.warnings.some(warning => warning.includes("exposure"))).toBe(true);

    const copilot = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "copilot" });
    expect(copilot.mcp).toMatchObject({ status: "missing", path: "~/.copilot/mcp-config.json", detail: "not installed" });
    expect(copilot.warnings.some(warning => warning.includes("exposure"))).toBe(false);

    const kilo = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "kilo" });
    expect(kilo.mcp).toMatchObject({ status: "off", path: "~/.config/kilo/kilo.jsonc" });

    const antigravity = await invoke<LightRuntimeHealth>("get_light_runtime_health", { harness: "antigravity" });
    expect(antigravity.mcp).toMatchObject({ status: "off", path: "~/.gemini/config/mcp_config.json" });
    expect(antigravity.cli).toMatchObject({ status: "found", detail: "Antigravity 1.5.18; paths checked with agy 1.5.18" });
    expect(antigravity.skills.roots).toEqual(["~/.gemini/config/skills"]);
  });
});

describe("mock backend: skill and agent files in conflict or kept", () => {
  const statusOf = async (surface: "skills" | "claude_agents") =>
    (await invoke<InstallationStatus>("get_installation_status", { surfaces: [surface] })).surfaces[0]!;

  it("reports units in conflict first and a kept one with a bundled update waiting", async () => {
    const skills = await statusOf("skills");
    expect(skills.files).toMatchObject({ conflicts: 5, kept: 1, kept_updates: 1 });
    expect(skills.files!.units.map(unit => [unit.key, unit.state])).toEqual([
      ["skill:claude:tdd", "conflict"],
      ["skill:agents:security-audit", "conflict"],
      ["skill:claude:diagnose", "kept"],
    ]);
    const agents = await statusOf("claude_agents");
    expect(agents.files!.units.map(unit => unit.key)).toEqual(["agent:verifier", "agent:sentinel"]);
  });

  it("diffs a unit, withholding what it must not show, and refuses a unit that is not listed", async () => {
    const diff = await invoke<FileDiffView>("preview_file_diff", { surface: "skills", unit: "skill:agents:security-audit" });
    expect(diff.files.map(file => [file.rel, file.kind])).toEqual([
      ["HUNTING.md", "text"],
      ["CLIENT-SIDE.md", "identical_text"],
      ["assets/report.bin", "binary"],
      ["scripts/deploy.sh", "withheld"],
    ]);
    await expect(invoke("preview_file_diff", { surface: "skills", unit: "skill:claude:nope" })).rejects.toThrow("no conflicting or kept files");
  });

  it("keeps and hands back a unit like the backend does, and the surface follows", async () => {
    await invoke("set_files_kept", { surface: "claude_agents", units: ["agent:verifier"], kept: true });
    expect((await statusOf("claude_agents")).files).toMatchObject({ conflicts: 0, kept: 2 });
    expect((await invoke<InstallationStatus>("get_installation_status", { surfaces: ["claude_agents"] })).counts.kept_count).toBe(2);
    await invoke("set_files_kept", { surface: "claude_agents", units: ["agent:verifier"], kept: false });
    expect((await statusOf("claude_agents")).files).toMatchObject({ conflicts: 1, kept: 1 });
    await expect(invoke("set_files_kept", { surface: "claude_agents", units: ["agent:nope"], kept: true })).rejects.toThrow("no conflicting or kept files");
    await expect(invoke("set_files_kept", { surface: "claude_agents", units: [], kept: true })).rejects.toThrow("at least one");
  });

  it("takes the bundled version of a unit only with the preview's own proof, and the rollback brings the conflict back", async () => {
    const preview = await invoke<TakeBundledPreview>("preview_take_bundled", { surface: "claude_agents", units: ["agent:sentinel"] });
    expect(preview.units).toHaveLength(1);
    expect(preview.units[0]!.files[0]).toMatchObject({ rel: "sentinel.md", state: "kept", backup_name: expect.stringContaining("artifacts/") });
    expect(preview.units[0]!.diff.files[0]!.kind).toBe("text");
    await expect(invoke("preview_take_bundled", { surface: "claude_agents", units: ["agent:nope"] })).rejects.toThrow("no conflicting or kept files");

    // Proof from nowhere, or for another preview, changes nothing.
    await expect(
      invoke("apply_take_bundled", { surface: "claude_agents", units: ["agent:sentinel"], planFingerprint: "0".repeat(64), previewToken: preview.preview_token }),
    ).rejects.toThrow("mismatch");
    expect((await statusOf("claude_agents")).files!.units.map(unit => unit.key)).toContain("agent:sentinel");

    const result = await invoke<SetupResult>("apply_take_bundled", {
      surface: "claude_agents",
      units: ["agent:sentinel"],
      planFingerprint: preview.plan_fingerprint,
      previewToken: preview.preview_token,
    });
    expect(result).toMatchObject({ success: true, applied: ["~/.claude/agents/sentinel.md"] });
    expect((await statusOf("claude_agents")).files!.units.map(unit => unit.key)).toEqual(["agent:verifier"]);
    // A token is used once.
    await expect(
      invoke("apply_take_bundled", { surface: "claude_agents", units: ["agent:sentinel"], planFingerprint: preview.plan_fingerprint, previewToken: preview.preview_token }),
    ).rejects.toThrow("mismatch");

    const rolled = await invoke<SetupResult>("rollback_setup_transaction", { transactionId: result.transaction_id, dryRun: false });
    expect(rolled.success).toBe(true);
    // The file is back, but not the choice to keep it.
    expect((await statusOf("claude_agents")).files!.units.map(unit => [unit.key, unit.state])).toEqual([
      ["agent:verifier", "conflict"],
      ["agent:sentinel", "conflict"],
    ]);
  });
});

describe("mock backend: pack routing", () => {
  it("lists the routing lines a pack adds, a pack whose routing.md is not used, and the routing in the base", async () => {
    const library = await invoke<PackLibrary>("list_pack_skills");
    const mine = library.packs.find(pack => pack.name === "mine")!;
    expect(mine.routing).toEqual(["- Release checklists: `my-checklist`."]);
    expect(mine.routing_problem).toBeNull();
    expect(library.packs.find(pack => pack.name === "team")!.routing_problem).toMatch(/^routing\.md is not used: /);
    const template = await invoke<DocumentContent>("read_agent_template");
    expect(template.content).toContain("## Pack skill routing\n");
    expect(template.content).toContain("### mine pack\n- Release checklists: `my-checklist`.\n");
  });
});

describe("mock backend: comment policy", () => {
  it("starts at harness default, keeps a chosen level across reads and composes it into the base", async () => {
    expect(await invoke<CommentPolicyChoice>("get_comment_policy")).toEqual({ level: "harness_default", problem: null });
    expect((await invoke<DocumentContent>("read_agent_template")).content).not.toContain("## Code comments");

    await invoke("set_comment_policy", { level: "minimal" });
    expect(await invoke<CommentPolicyChoice>("get_comment_policy")).toEqual({ level: "minimal", problem: null });
    const template = (await invoke<DocumentContent>("read_agent_template")).content;
    expect(template).toContain("\n## Code comments\nComment only what the code cannot show");
    expect(template.match(/## Code comments/g)).toHaveLength(1);

    await invoke("set_comment_policy", { level: "off" });
    expect((await invoke<DocumentContent>("read_agent_template")).content).toContain("## Code comments\nAdd no comments except");
    await expect(invoke("set_comment_policy", { level: "loud" })).rejects.toThrow(/unknown comment policy/);
    expect((await invoke<CommentPolicyChoice>("get_comment_policy")).level).toBe("off");

    await invoke("set_comment_policy", { level: "harness_default" });
    expect((await invoke<DocumentContent>("read_agent_template")).content).not.toContain("## Code comments");
  });
});

describe("mock backend: answer style", () => {
  it("starts at harness default, keeps a chosen level across reads and composes it after Communication", async () => {
    expect(await invoke<AnswerStyleChoice>("get_answer_style")).toEqual({ level: "harness_default", problem: null });
    const bundled = (await invoke<DocumentContent>("read_agent_template")).content;
    expect(bundled).not.toContain("## Answer style");

    await invoke("set_answer_style", { level: "plain" });
    expect(await invoke<AnswerStyleChoice>("get_answer_style")).toEqual({ level: "plain", problem: null });
    const template = (await invoke<DocumentContent>("read_agent_template")).content;
    expect(template).toContain("\n\n## Answer style\n");
    expect(template.match(/## Answer style/g)).toHaveLength(1);
    // Right after the Communication section, before the section that follows it.
    expect(template.indexOf("## Answer style")).toBeGreaterThan(template.indexOf("## Communication"));
    expect(template.indexOf("## Answer style")).toBeLessThan(template.indexOf("## Verification"));
    await expect(invoke("set_answer_style", { level: "loud" })).rejects.toThrow(/unknown answer style/);
    expect((await invoke<AnswerStyleChoice>("get_answer_style")).level).toBe("plain");

    await invoke("set_answer_style", { level: "harness_default" });
    expect((await invoke<DocumentContent>("read_agent_template")).content).toBe(bundled);
  });
});

describe("mock backend: decision style", () => {
  it("starts at harness default, keeps a chosen level across reads and composes it after Communication", async () => {
    expect(await invoke<DecisionStyleChoice>("get_decision_style")).toEqual({ level: "harness_default", problem: null });
    const bundled = (await invoke<DocumentContent>("read_agent_template")).content;
    expect(bundled).not.toContain("## Decisions");

    await invoke("set_decision_style", { level: "as_questions" });
    expect(await invoke<DecisionStyleChoice>("get_decision_style")).toEqual({ level: "as_questions", problem: null });
    const template = (await invoke<DocumentContent>("read_agent_template")).content;
    expect(template).toContain("\n\n## Decisions\n");
    expect(template.match(/## Decisions/g)).toHaveLength(1);
    // Right after the Communication section, before the section that follows it.
    expect(template.indexOf("## Decisions")).toBeGreaterThan(template.indexOf("## Communication"));
    expect(template.indexOf("## Decisions")).toBeLessThan(template.indexOf("## Verification"));
    await expect(invoke("set_decision_style", { level: "loud" })).rejects.toThrow(/unknown decision style/);
    expect((await invoke<DecisionStyleChoice>("get_decision_style")).level).toBe("as_questions");

    // With the answer style on, the decisions follow its section.
    await invoke("set_answer_style", { level: "plain" });
    const both = (await invoke<DocumentContent>("read_agent_template")).content;
    expect(both.match(/## Answer style/g)).toHaveLength(1);
    expect(both.match(/## Decisions/g)).toHaveLength(1);
    expect(both.indexOf("## Communication")).toBeLessThan(both.indexOf("## Answer style"));
    expect(both.indexOf("## Answer style")).toBeLessThan(both.indexOf("## Decisions"));
    expect(both.indexOf("## Decisions")).toBeLessThan(both.indexOf("## Verification"));
    await invoke("set_answer_style", { level: "harness_default" });

    await invoke("set_decision_style", { level: "harness_default" });
    expect((await invoke<DocumentContent>("read_agent_template")).content).toBe(bundled);
  });
});

describe("mock backend: the Library edits only personal docs", () => {
  it("lists bundled docs and personal docs with the ids and sources the backend gives", async () => {
    const docs = await invoke<DocSummary[]>("list_docs");
    expect(docs.filter(doc => doc.source === "custom").map(doc => doc.id)).toEqual(["custom:project-notes"]);
    expect(docs.filter(doc => doc.source !== "custom").every(doc => doc.source === "curated" && !doc.id.startsWith("custom:"))).toBe(true);
  });

  it("shows a bundled item by its path in the bundle, like the backend, and keeps the workspace for personal docs", async () => {
    const docs = await invoke<DocSummary[]>("list_docs");
    for (const doc of docs.filter(doc => doc.source === "curated")) {
      expect(doc.path).toBe(doc.id);
      expect(await invoke<DocumentContent>("read_doc", { id: doc.id })).toMatchObject({ path: doc.id, source: "curated" });
    }
    expect(docs.find(doc => doc.id === "custom:project-notes")!.path).toMatch(/^\/.*\/docs\/context\/project-notes\.md$/);
    expect(await invoke<DocumentContent>("read_agent_template")).toMatchObject({ path: "templates/global-agent-rules.md", source: "curated" });
    expect(await invoke<DocumentContent>("read_opencode_config_source", { sourceType: "base" })).toMatchObject({ path: "templates/opencode.base.json", source: "curated" });
    const [skill] = await invoke<SkillSummary[]>("list_skills");
    expect(skill!.path).toMatch(/^skills\/.+\/SKILL\.md$/);
    expect(await invoke<DocumentContent>("read_skill", { id: skill!.id })).toMatchObject({ path: skill!.path, source: "curated" });
  });

  it("does not answer the removed docs health command: the bundle cannot miss a doc", async () => {
    await expect(invoke("get_docs_health", {})).rejects.toThrow("unhandled command");
  });

  it("refuses to save or open a bundled doc, and saves, opens and creates personal docs", async () => {
    await expect(invoke("save_doc", { id: "README.md", content: "edited" })).rejects.toThrow("read-only here");
    await expect(invoke("open_doc", { id: "README.md" })).rejects.toThrow("read-only here");
    expect(await invoke<ActionResult>("save_doc", { id: "custom:project-notes", content: "# Notes\n" })).toMatchObject({ success: true });
    expect(await invoke<ActionResult>("open_doc", { id: "custom:project-notes" })).toMatchObject({ success: true });
    const created = await invoke<DocumentContent>("create_doc", { title: "Mine", slug: "mine", content: null });
    expect(created).toMatchObject({ id: "custom:mine", source: "custom", section: "Context" });
  });

  it("refuses a personal skill save that would break the skill, in the backend's words", async () => {
    const [bundled] = await invoke<SkillSummary[]>("list_skills");
    await invoke("copy_skill_to_pack", { name: bundled!.name, newName: "mock-copy" });
    const id = "pack:personal/mock-copy";
    const opened = await invoke<DocumentContent>("read_skill", { id });
    const save = (content: string) => invoke<ActionResult>("save_pack_skill", { id, content, expectedRevision: opened.revision });
    await expect(save("no frontmatter")).rejects.toThrow("The frontmatter cannot be read");
    await expect(save("---\nname: other\ndescription: d\ntargets: codex\n---\n")).rejects.toThrow("must stay mock-copy");
    await expect(save("---\nname: mock-copy\ndescription:\ntargets: codex\n---\n")).rejects.toThrow("description in the frontmatter cannot be empty");
    await expect(save("---\nname: mock-copy\ndescription: d\ntargets: [codex, nope]\n---\n")).rejects.toThrow("targets in the frontmatter must list harnesses");
    expect(await save("---\nname: mock-copy\ndescription: d\ntargets: [codex, claude]\n---\nbody\n")).toMatchObject({ success: true });
    // Without `targets` a pack skill is for every harness.
    const reopened = await invoke<DocumentContent>("read_skill", { id });
    expect(await invoke<ActionResult>("save_pack_skill", { id, content: "---\nname: mock-copy\ndescription: d\n---\nbody\n", expectedRevision: reopened.revision })).toMatchObject({ success: true });
  });

  it("previews, imports, copies and undoes a skill import into pack:imported, like the backend", async () => {
    const preview = await invoke<SkillImportPreview>("preview_skill_import", { paths: ["~/Downloads/skills-repo"] });
    expect(preview.token).toEqual(expect.any(String));
    expect(preview.candidates.map(c => [c.name, c.status, c.collision])).toEqual([
      ["changelog-writer", "new", null],
      ["tdd", "new", "bundled"],
      ["git-context", "new", null],
      ["Notes_Helper", "refused", null],
    ]);
    // A bundled name is kept, but stays behind the bundled skill, so it takes no routing line yet.
    await expect(invoke("commit_skill_import", { token: preview.token, selection: ["1"], renames: {}, routing: { "1": "Writing tests" } })).rejects.toThrow("until you pick Use mine");
    const again = await invoke<SkillImportPreview>("preview_skill_import", { paths: ["~/Downloads/skills-repo"] });
    const result = await invoke<SkillImportResult>("commit_skill_import", { token: again.token, selection: ["0", "1"], renames: { "1": "tdd-imported" }, routing: { "0": "Writing changes" } });
    expect(result).toEqual({ imported: ["changelog-writer", "tdd-imported"], updated: [] });
    const packs = await invoke<PackLibrary>("list_pack_skills");
    expect(packs.skills.filter(s => s.pack === "imported").map(s => s.name)).toEqual(["changelog-writer", "pdf-tools", "tdd-imported"]);
    expect(packs.packs.find(p => p.name === "imported")?.routing).toContain("- Writing changes: `changelog-writer`.");
    await invoke("set_imported_skill_routing", { name: "changelog-writer", when: "Release notes" });
    expect((await invoke<PackLibrary>("list_pack_skills")).packs.find(p => p.name === "imported")?.routing).toContain("- Release notes: `changelog-writer`.");
    expect(packs.undo_import).toEqual({ action: "import", name: "tdd-imported" });
    expect((await invoke<DocumentContent>("read_skill", { id: "pack:imported/tdd-imported" })).content).toContain("name: tdd-imported");
    await invoke("copy_skill_to_pack", { name: "pack:imported/changelog-writer", newName: "changelog-mine" });
    expect((await invoke<DocumentContent>("read_skill", { id: "pack:personal/changelog-mine" })).content).toContain("name: changelog-mine");
    await invoke("undo_last_import");
    await invoke("remove_imported_skill", { name: "changelog-writer" });
    expect((await invoke<PackLibrary>("list_pack_skills")).undo_import).toEqual({ action: "remove", name: "changelog-writer" });
    await invoke("undo_last_import");
    const after = await invoke<PackLibrary>("list_pack_skills");
    expect(after.skills.filter(s => s.pack === "imported").map(s => s.name)).toEqual(["changelog-writer", "pdf-tools"]);
    expect(after.packs.find(p => p.name === "imported")?.routing).toContain("- Release notes: `changelog-writer`.");
  });

  it("saves a personal skill in the older top-level layout, the spec layout or both, byte for byte", async () => {
    const [bundled] = await invoke<SkillSummary[]>("list_skills");
    await invoke("copy_skill_to_pack", { name: bundled!.name, newName: "layout-copy" });
    const id = "pack:personal/layout-copy";
    for (const content of [
      "---\nname: layout-copy\ndescription: d\ncategory: testing\ntargets: codex, claude\n---\nbody\n",
      "---\nname: layout-copy\ndescription: d\nlicense: MIT\nmetadata:\n  category: testing\n  targets: codex, pi\n---\nbody\n",
      "---\nname: layout-copy\ndescription: d\ntargets: nope\nmetadata:\n  targets: grok\n---\nbody\n",
    ]) {
      const opened = await invoke<DocumentContent>("read_skill", { id });
      expect(await invoke<ActionResult>("save_pack_skill", { id, content, expectedRevision: opened.revision })).toMatchObject({ success: true });
      expect((await invoke<DocumentContent>("read_skill", { id })).content).toBe(content);
    }
    const opened = await invoke<DocumentContent>("read_skill", { id });
    await expect(invoke("save_pack_skill", {
      id,
      content: "---\nname: layout-copy\ndescription: d\ntargets: codex\nmetadata:\n  targets: nope\n---\n",
      expectedRevision: opened.revision,
    })).rejects.toThrow("targets in the frontmatter must list harnesses");
  });

  it("refuses a personal doc save whose revision is no longer the file's, like the backend", async () => {
    const opened = await invoke<DocumentContent>("read_doc", { id: "custom:project-notes" });
    expect(opened.revision).toEqual(expect.any(String));
    expect(await invoke<ActionResult>("save_doc", { id: opened.id, content: "# Elsewhere\n", expectedRevision: opened.revision })).toMatchObject({ success: true });
    await expect(invoke("save_doc", { id: opened.id, content: "# Mine\n", expectedRevision: opened.revision })).rejects.toThrow("changed on disk");
  });

  it("does not answer the removed commands that edited or opened bundled items", async () => {
    const removed = [
      "save_agent_template",
      "save_agent_source",
      "save_opencode_config_source",
      "open_agent_template",
      "open_agent_source",
      "open_config_template",
      "open_opencode_config_source",
      "open_skill",
    ];
    for (const cmd of removed) {
      await expect(invoke(cmd, {})).rejects.toThrow("unhandled command");
    }
  });
});

describe("mock backend: the Library edits the refinements below the rules base", () => {
  it("lists the rules file of each enabled harness, with what the Library may do with it", async () => {
    const files = await invoke<RulesFileSummary[]>("list_rules_files");
    expect(files.map(file => [file.surface, file.editable, file.conflict])).toEqual([
      ["claude_rules", true, "base_block_edited"],
      ["codex_rules", true, null],
      ["open_code_rules", false, "legacy_diverged"],
    ]);
    expect(files[2]!.reason).toContain("no base block");
    // Copilot, Pi and Kilo are off until Settings turns them on, so nothing is listed or opened for them.
    await expect(invoke("read_rules_file", { surface: "pi_rules" })).rejects.toThrow("disabled");
    await expect(invoke("open_rules_file", { surface: "pi_rules" })).rejects.toThrow("disabled");
  });

  it("saves refinements only with the revision they were opened with, and refuses a file without a block", async () => {
    const opened = await invoke<RulesFileContent>("read_rules_file", { surface: "codex_rules" });
    expect(opened.before).toContain("<!-- END RIGGVERK BASE -->");
    expect(opened.refinements).not.toContain("RIGGVERK BASE");
    await expect(
      invoke("save_rules_refinements", { surface: "codex_rules", content: "mine\n", expectedRevision: "stale" }),
    ).rejects.toThrow("changed on disk");
    expect(
      await invoke<ActionResult>("save_rules_refinements", { surface: "codex_rules", content: opened.refinements, expectedRevision: opened.revision }),
    ).toMatchObject({ success: true, stdout: "unchanged" });
    expect(
      await invoke<ActionResult>("save_rules_refinements", { surface: "codex_rules", content: "mine\n", expectedRevision: opened.revision }),
    ).toMatchObject({ success: true, stdout: "saved with backup" });
    const saved = await invoke<RulesFileContent>("read_rules_file", { surface: "codex_rules" });
    expect(saved).toMatchObject({ refinements: "mine\n", refinement_lines: 1 });
    expect(saved.revision).not.toBe(opened.revision);

    await expect(
      invoke("save_rules_refinements", { surface: "open_code_rules", content: "mine\n", expectedRevision: "any" }),
    ).rejects.toThrow("no base block");
    expect(await invoke<ActionResult>("open_rules_file", { surface: "open_code_rules" })).toMatchObject({ success: true });
  });
});

describe("mock backend: the Library without a valid workspace", () => {
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=error");
    await import("./mockBackend");
  });

  it("still lists and reads every bundled source, and has no personal doc", async () => {
    const diagnostics = await invoke<WorkspaceDiagnostics>("get_workspace_diagnostics");
    expect(diagnostics.valid).toBe(false);
    const docs = await invoke<DocSummary[]>("list_docs");
    expect(docs.length).toBeGreaterThan(0);
    expect(docs.every(doc => doc.source === "curated")).toBe(true);
    expect(await invoke<DocumentContent>("read_doc", { id: docs[0]!.id })).toMatchObject({ source: "curated" });
    expect((await invoke<SkillSummary[]>("list_skills")).length).toBeGreaterThan(0);
    expect(await invoke<DocumentContent>("read_agent_template")).toMatchObject({ source: "curated" });
    expect(await invoke<DocumentContent>("read_opencode_config_source", { sourceType: "base" })).toMatchObject({ source: "curated" });
  });

  it("refuses the personal docs, which live in the workspace folder", async () => {
    await expect(invoke("read_doc", { id: "custom:project-notes" })).rejects.toThrow("invalid workspace path");
    await expect(invoke("save_doc", { id: "custom:project-notes", content: "# Notes\n" })).rejects.toThrow("invalid workspace path");
    await expect(invoke("create_doc", { title: "Mine", slug: "mine", content: null })).rejects.toThrow("invalid workspace path");
  });
});

describe("mock backend: the workspace folder", () => {
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=conflict");
    await import("./mockBackend");
  });

  it("has no folder chooser command, like the backend", async () => {
    await expect(invoke("try_set_active_workspace_path", { path: "/tmp/other" })).rejects.toThrow("unhandled command");
  });

  it("still resets to the default folder", async () => {
    const saved = await invoke<{ workspace_path: string | null }>("reset_active_workspace_path");
    expect(saved.workspace_path).toBeNull();
  });
});

describe("mock backend: OpenCode critic model", () => {
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=empty");
    await import("./mockBackend");
  });

  it("keeps critic and subagent pins separate through save, install, clear and reset", async () => {
    const defaults = await invoke<OpenCodeModelSelection>("read_opencode_model_selection");
    const health = () => invoke<OpenCodeRuntimeHealth>("get_opencode_runtime_health");
    const save = (criticModel: string | null, subagentModel: string | null = "cheap/fast") => invoke("update_opencode_model_selection", {
      model: defaults.model, smallModel: defaults.small_model, subagentModel, criticModel,
    });
    const install = async () => {
      const plan = await invoke<SetupPlan>("preview_setup", { surfaces: ["open_code_config"] });
      return invoke<SetupResult>("apply_setup", { surfaces: ["open_code_config"], skipManual: true, planFingerprint: plan.plan_fingerprint, previewToken: plan.preview_token });
    };
    await save("  strong/critic  ");
    expect(await invoke<OpenCodeModelSelection>("read_opencode_model_selection")).toMatchObject({
      critic_model: "strong/critic", critic_source: "override", subagent_model: "cheap/fast", model_source: "bundled default",
    });
    expect((await health()).config_diverged_keys).toHaveLength(5);
    expect((await install()).success).toBe(true);
    expect(await health()).toMatchObject({ config_status: "synced", subagent_model: "cheap/fast", critic_model: "strong/critic" });

    await save("other/critic");
    expect((await health()).config_diverged_keys).toEqual(["agent.inspector.model"]);
    await save(null);
    expect((await health()).config_diverged_keys).toEqual(["agent.inspector.model"]);
    expect((await install()).success).toBe(true);
    expect(await health()).toMatchObject({ config_status: "synced", subagent_model: "cheap/fast", critic_model: "cheap/fast" });

    await save("strong/critic", null);
    expect((await install()).success).toBe(true);
    expect(await health()).toMatchObject({ config_status: "synced", subagent_model: null, critic_model: "strong/critic" });
    const before = await invoke<OpenCodeModelSelection>("read_opencode_model_selection");
    for (const bad of ["nope", "bad//model", "bad/mod el", "bad/model/"]) {
      await expect(save(bad)).rejects.toThrow("provider/model");
      expect(await invoke("read_opencode_model_selection")).toEqual(before);
    }

    await invoke("reset_opencode_model_selection");
    expect((await health()).config_diverged_keys).toEqual(["agent.inspector.model"]);
    expect((await install()).success).toBe(true);
    expect(await health()).toMatchObject({ config_status: "synced", subagent_model: null, critic_model: null });
    expect(await invoke("read_opencode_model_selection")).toEqual(defaults);
  });
});

describe("mock backend: keep mine for the Codex config", () => {
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=conflict");
    await import("./mockBackend");
  });

  const configRow = async () =>
    (await invoke<InstallationStatus>("get_installation_status", { surfaces: ["codex_config"] })).surfaces.find(row => row.surface === "codex_config")!;
  const health = () => invoke<{ config_status: string; config_kept: string[] }>("get_codex_runtime_health");

  const reviewed = [{ key: "approvals_reviewer", value: "auto_review" }];

  it("shows the owner's conflict, keeps the key the way the app does, and hands it back", async () => {
    const { settings } = await invoke<{ settings: { enabled_target_ids: string[] } }>("get_settings");
    expect(settings.enabled_target_ids).toContain("codex_config");

    expect(await configRow()).toMatchObject({
      state: "conflict",
      codex_config: { kept: [], differing: [{ key: "approvals_reviewer", value: "auto_review" }] },
    });
    expect((await configRow()).detail).toContain("m keeps your value");
    expect(await health()).toMatchObject({ config_status: "diverged", config_kept: [] });

    await expect(invoke("set_codex_config_kept", { kept: true })).rejects.toThrow("review the Codex config values");
    await invoke("set_codex_config_kept", { kept: true, expected: reviewed });
    expect(await configRow()).toMatchObject({
      state: "current",
      detail: "you keep approvals_reviewer = auto_review; other managed keys follow Riggverk",
      codex_config: { kept: [{ key: "approvals_reviewer", value: "auto_review" }], differing: [] },
    });
    expect(await health()).toMatchObject({ config_kept: ["approvals_reviewer"] });
    await expect(invoke("set_codex_config_kept", { kept: true, expected: reviewed })).rejects.toThrow("nothing to keep");

    await invoke("set_codex_config_kept", { kept: false });
    expect(await configRow()).toMatchObject({ state: "conflict", codex_config: { kept: [] } });
  });

  it("names Riggverk's value next to the user's, and uses the defaults only with the preview's own proof", async () => {
    await invoke("set_codex_config_kept", { kept: false });
    expect((await configRow()).codex_config).toMatchObject({
      differing: [{ key: "approvals_reviewer", value: "auto_review" }],
      expected: [{ key: "approvals_reviewer", value: "user" }],
    });

    const preview = await invoke<CodexConfigDefaultsPreview>("preview_codex_config_defaults");
    expect(preview.keys).toEqual([{ key: "approvals_reviewer", yours: "auto_review", riggverk: "user" }]);
    expect(preview.diff).toBe('- approvals_reviewer = "auto_review"\n+ approvals_reviewer = "user"');
    await expect(
      invoke("apply_codex_config_defaults", { planFingerprint: "0".repeat(64), previewToken: preview.preview_token }),
    ).rejects.toThrow("mismatch");
    expect((await configRow()).state).toBe("conflict");

    const result = await invoke<SetupResult>("apply_codex_config_defaults", {
      planFingerprint: preview.plan_fingerprint,
      previewToken: preview.preview_token,
    });
    expect(result.success).toBe(true);
    expect(await configRow()).toMatchObject({ state: "current" });
    expect((await configRow()).codex_config).toBeUndefined();
    // Like the backend, the run is in the history.
    expect((await invoke<SetupHistoryEntry[]>("list_setup_history"))[0]).toMatchObject({
      transaction_id: result.transaction_id,
      status: "applied",
      surfaces: ["codex_config"],
      changes: [{ surface: "codex_config", kind: "update", path: "~/.codex/config.toml", applied: true, restored: false }],
    });
    // Nothing differs now, and the proof is spent.
    await expect(invoke("preview_codex_config_defaults")).rejects.toThrow("nothing to reset");
    await expect(
      invoke("apply_codex_config_defaults", { planFingerprint: preview.plan_fingerprint, previewToken: preview.preview_token }),
    ).rejects.toThrow("mismatch");

    const rolled = await invoke<SetupResult>("rollback_setup_transaction", { transactionId: result.transaction_id, dryRun: false });
    expect(rolled.success).toBe(true);
    expect(await configRow()).toMatchObject({ state: "conflict", codex_config: { differing: [{ key: "approvals_reviewer", value: "auto_review" }] } });
    expect((await invoke<SetupHistoryEntry[]>("list_setup_history"))[0]).toMatchObject({ transaction_id: result.transaction_id, status: "rolled_back" });
  });
});


describe("mock backend: setup history", () => {
  // The tests above write runs of their own into the history; these read the seeded one.
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=conflict");
    await import("./mockBackend");
  });

  it("returns receipt-shaped entries newest first with Undo only on the newest completed run", async () => {
    const history = await invoke<SetupHistoryEntry[]>("list_setup_history");
    expect(history).toHaveLength(3);
    expect(history.map(entry => entry.status)).toEqual(["applied", "rolled_back", "applied"]);
    expect(history.map(entry => entry.transaction_id)).toEqual(
      history.map(entry => entry.transaction_id).sort().reverse(),
    );
    expect(history.filter(entry => entry.undoable)).toEqual([history[0]]);
    expect(history[0]).toMatchObject({
      is_newest_completed: true,
      operation_counts: { create: 1, update: 1, remove: 0 },
      receipt: { synced: ["codex_rules", "open_code_config"], left_for_you: [{ surface: "cursor_agents", reason: "conflict" }] },
    });
    expect(history[2]!.receipt).toBeNull();
    expect(history[2]!.finished_at).toBeNull();
    for (const entry of history) {
      expect(entry.created_at).toMatch(/^\d+$/);
      expect(entry.surfaces.length).toBeGreaterThan(0);
      expect(entry.changes).toHaveLength(Object.values(entry.operation_counts).reduce((sum, count) => sum + count, 0));
      expect(entry.changes.every(change => change.path.startsWith("~/"))).toBe(true);
    }
    expect(JSON.stringify(history)).not.toContain("/Users/");
    expect(JSON.stringify(history)).not.toContain("workspace_key");
  });

  it("honors the limit including zero and rejects invalid u32 values", async () => {
    expect(await invoke("list_setup_history", { limit: 1 })).toHaveLength(1);
    expect(await invoke("list_setup_history", { limit: 0 })).toEqual([]);
    expect(await invoke("list_setup_history", { limit: null })).toHaveLength(3);
    await expect(invoke("list_setup_history", { limit: -1 })).rejects.toThrow("unsigned 32-bit");
  });

  // Last in the file: it undoes the newest run, which the tests above read as the newest completed one.
  it("undoes a history run only after a real rollback, and hands the offer to the next completed run", async () => {
    const [newest, , oldest] = await invoke<SetupHistoryEntry[]>("list_setup_history");
    const dry = await invoke<SetupResult>("rollback_setup_transaction", { transactionId: newest!.transaction_id, dryRun: true });
    expect(dry).toMatchObject({ success: true, rolled_back: [] });
    expect(dry.applied).toEqual(newest!.changes.map(change => change.path));
    expect((await invoke<SetupHistoryEntry[]>("list_setup_history"))[0]).toMatchObject({ status: "applied", undoable: true });

    const done = await invoke<SetupResult>("rollback_setup_transaction", { transactionId: newest!.transaction_id, dryRun: false });
    expect(done.success).toBe(true);
    const after = await invoke<SetupHistoryEntry[]>("list_setup_history");
    expect(after[0]).toMatchObject({ status: "rolled_back", undoable: false, is_newest_completed: false });
    expect(after[0]!.changes.every(change => change.restored)).toBe(true);
    expect(after.filter(entry => entry.undoable).map(entry => entry.transaction_id)).toEqual([oldest!.transaction_id]);
    // A run that is not offered cannot be undone.
    const refused = await invoke<SetupResult>("rollback_setup_transaction", { transactionId: after[1]!.transaction_id, dryRun: true });
    expect(refused.success).toBe(false);
  });
});

describe("mock backend: an install run", () => {
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=default");
    await import("./mockBackend");
  });

  const SURFACES = ["claude_rules", "claude_agents"];

  it("needs the preview's fingerprint and its one-time token, like the backend", async () => {
    await expect(invoke("apply_setup", { surfaces: SURFACES, skipManual: true })).rejects.toThrow(/fingerprint required/i);
    const plan = await invoke<SetupPlan>("preview_setup", { surfaces: SURFACES });
    await expect(invoke("apply_setup", { surfaces: SURFACES, skipManual: true, planFingerprint: "fp-other", previewToken: plan.preview_token })).rejects.toThrow(/mismatch/i);
    await expect(invoke("apply_setup", { surfaces: SURFACES, skipManual: true, planFingerprint: plan.plan_fingerprint, previewToken: "tok-other" })).rejects.toThrow(/token/i);
  });

  it("lands in the history, and undoing it marks the entry undone and puts back what it changed", async () => {
    const before = await invoke<SetupHistoryEntry[]>("list_setup_history");
    const plan = await invoke<SetupPlan>("preview_setup", { surfaces: SURFACES });
    const result = await invoke<SetupResult>("apply_setup", { surfaces: SURFACES, skipManual: true, planFingerprint: plan.plan_fingerprint, previewToken: plan.preview_token });
    expect(result.success).toBe(true);
    // The token is spent.
    await expect(invoke("apply_setup", { surfaces: SURFACES, skipManual: true, planFingerprint: plan.plan_fingerprint, previewToken: plan.preview_token })).rejects.toThrow();

    const after = await invoke<SetupHistoryEntry[]>("list_setup_history");
    expect(after).toHaveLength(before.length + 1);
    expect(after[0]).toMatchObject({ transaction_id: result.transaction_id, status: "applied", undoable: true, is_newest_completed: true, harnesses: ["claude"] });
    expect(after.slice(1).some(entry => entry.undoable)).toBe(false);

    await invoke("rollback_setup_transaction", { transactionId: result.transaction_id, dryRun: false });
    const undone = await invoke<SetupHistoryEntry[]>("list_setup_history");
    expect(undone[0]).toMatchObject({ status: "rolled_back", undoable: false });
    const status = await invoke<InstallationStatus>("get_installation_status", { surfaces: SURFACES });
    expect(status.surfaces.map(surface => surface.state)).toEqual(["update_available", "update_available"]);
  });
});

describe("mock backend: pack skills in the skills review", () => {
  beforeAll(async () => {
    vi.resetModules();
    window.history.replaceState(null, "", "/?mock=update");
    await import("./mockBackend");
  });

  it("names the active pack skills of each folder line with the enabled harnesses that read it, like the backend", async () => {
    const plan = await invoke<SetupPlan>("preview_setup", { surfaces: ["skills"] });
    const op = plan.operations.find(entry => entry.surface === "skills")!;
    const named = (op.pack_writes ?? []).map(write => [op.details![write.line]!.split(" (")[0], write.pack, write.skills, write.harnesses]);
    // Default harnesses: Codex, OpenCode and Cursor read ~/.agents/skills; Claude, OpenCode and Cursor ~/.claude/skills.
    expect(named).toEqual([
      ["+ ~/.agents/skills", "imported", 1, ["codex", "opencode", "cursor"]],
      ["+ ~/.agents/skills", "mine", 1, ["codex", "opencode", "cursor"]],
      ["~ ~/.claude/skills", "imported", 1, ["opencode", "claude", "cursor"]],
      ["~ ~/.claude/skills", "mine", 1, ["opencode", "claude", "cursor"]],
    ]);
  });

  it("removes a disabled pack skill on a line of its own per folder, naming its pack", async () => {
    await invoke("set_skills_enabled", { names: ["my-checklist"], enabled: false });
    try {
      const plan = await invoke<SetupPlan>("preview_setup", { surfaces: ["skills"] });
      const op = plan.operations.find(entry => entry.surface === "skills")!;
      const named = (op.pack_writes ?? []).map(write => [op.details![write.line]!.split(" (")[0], write.pack, write.harnesses]);
      expect(named).toEqual([
        ["+ ~/.agents/skills", "imported", ["codex", "opencode", "cursor"]],
        ["~ ~/.claude/skills", "imported", ["opencode", "claude", "cursor"]],
        ["- ~/.agents/skills/my-checklist", "mine", ["codex", "opencode", "cursor"]],
        ["- ~/.claude/skills/my-checklist", "mine", ["opencode", "claude", "cursor"]],
      ]);
    } finally {
      await invoke("set_skills_enabled", { names: ["my-checklist"], enabled: true });
    }
  });
});
