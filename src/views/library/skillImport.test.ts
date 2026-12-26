import { describe, expect, it } from "vitest";
import { packSkillSummaries } from "../../lib/packSkills";
import type { ImportCandidate, ImportFlag, PackLibrary, SkillSummary } from "../../types";
import { topicGroups, type LibraryModelInput } from "./model";
import {
  canImport,
  changeDiff,
  importDoneText,
  importNameProblem,
  orderedFlags,
  provenanceText,
  importInUse,
  isBundledName,
  renamedSkillMd,
} from "./skillImport";

function skill(id: string, name: string, group: string, packState?: SkillSummary["packState"]): SkillSummary {
  return { id, name, description: "", path: "", group, category: "", risk: "", targets: [], related: [], packState };
}

const SKILLS = [
  skill("tdd", "tdd", "bundled"),
  skill("pack:imported/pdf-tools", "pdf-tools", "pack:imported", "active"),
  skill("pack:team/shared", "shared", "pack:team", "active"),
];

function candidate(extra: Partial<ImportCandidate> = {}): ImportCandidate {
  return {
    key: "0", kind: "folder", source: "~/Downloads/x", name: "x", description: "d", license: "", compatibility: "",
    files: [], omitted: [], flags: [], problems: [], skill_md: "", digest: "sha256:example", status: "new", collision: null, changes: [], ...extra,
  };
}

describe("importNameProblem", () => {
  it("holds the Agent Skills name rule: lowercase letters, digits and single dashes, 1–64", () => {
    expect(importNameProblem("my-tdd", candidate(), SKILLS)).toBe("");
    for (const name of ["My-tdd", "my--tdd", "-tdd", "tdd-", "my_tdd", "a".repeat(65)]) {
      expect(importNameProblem(name, candidate(), SKILLS)).toMatch(/^Use 1–64 lowercase letters/);
    }
    expect(importNameProblem("", candidate(), SKILLS)).toBe("Give the skill a name.");
  });

  it("allows a bundled name, and refuses another pack's name and another import's name, but not the import it updates", () => {
    expect(importNameProblem("tdd", candidate(), SKILLS)).toBe("");
    expect(importNameProblem("shared", candidate(), SKILLS)).toBe("pack:team already has a skill named shared.");
    expect(importNameProblem("pdf-tools", candidate(), SKILLS)).toMatch(/^An imported skill is already named pdf-tools/);
    expect(importNameProblem("pdf-tools", candidate({ name: "pdf-tools" }), SKILLS)).toBe("");
  });

  it("tells a bundled skill's name, which an import stays behind until Use mine", () => {
    expect(isBundledName("tdd", SKILLS)).toBe(true);
    expect(isBundledName("pdf-tools", SKILLS)).toBe(false);
  });

  it("tells an import that is in use in place of the bundled skill", () => {
    expect(importInUse("tdd", SKILLS)).toBe(false);
    expect(importInUse("tdd", [...SKILLS, skill("pack:imported/tdd", "tdd", "pack:imported", "active")])).toBe(true);
    expect(importInUse("tdd", [...SKILLS, skill("pack:imported/tdd", "tdd", "pack:imported", "shadowed")])).toBe(false);
  });
});

describe("candidates", () => {
  it("can be ticked only when nothing refuses them and they change something", () => {
    expect(canImport(candidate())).toBe(true);
    expect(canImport(candidate({ status: "update" }))).toBe(true);
    expect(canImport(candidate({ status: "unchanged" }))).toBe(false);
    expect(canImport(candidate({ status: "refused", problems: ["SKILL.md is a link"] }))).toBe(false);
  });

  it("list the flags in a fixed order: keys that act without asking, ! commands, openai.yaml, scripts, binaries, Unicode", () => {
    const flag = (kind: ImportFlag["kind"], label: string): ImportFlag => ({ kind, label, detail: "" });
    const flags = [flag("unicode", "hidden Unicode"), flag("binary", "binary files"), flag("key", "model"), flag("shell", "! commands"), flag("executable", "scripts"), flag("openai", "agents/openai.yaml"), flag("key", "hooks"), flag("key", "allowed-tools")];
    expect(orderedFlags(flags).map(f => f.label)).toEqual(["allowed-tools", "hooks", "model", "! commands", "agents/openai.yaml", "scripts", "binary files", "hidden Unicode"]);
  });

  it("diff a changed text file and show nothing for a binary one", () => {
    expect(changeDiff({ path: "a.md", change: "changed", before: "one\n", after: "two\n" })).toBe("-one\n+two");
    expect(changeDiff({ path: "a.md", change: "added", before: null, after: "new\n" })).toBe("+new");
    expect(changeDiff({ path: "b.bin", change: "changed", before: null, after: null })).toBe("");
  });

  it("keeps a shadowed import distinct from an installed skill", () => {
    const result = { imported: ["tdd"], updated: [] };
    expect(importDoneText(result, SKILLS)).toContain("Use mine");
    expect(importDoneText(result, [...SKILLS, skill("pack:imported/tdd", "tdd", "pack:imported", "active")])).not.toContain("Use mine");
  });

  it("word the outcome, the source and require a scanned copy", () => {
    expect(importDoneText({ imported: ["a", "b"], updated: ["c"] })).toBe("Imported a, b · updated c · Review installation in Update");
    expect(importDoneText({ imported: [], updated: ["c"] })).toBe("Updated c · Review installation in Update");
    expect(provenanceText({ source: "~/Downloads/x", kind: "folder", imported_at: 1761984000, digest: "" })).toBe("imported from ~/Downloads/x on 2025-11-01");
    expect(canImport(candidate({ digest: "" }))).toBe(false);
  });
});

describe("the Library model of imports", () => {
  const library: PackLibrary = {
    folder: "~/.config/riggverk/packs",
    packs: [{ name: "imported", state: "ok", reason: "", forgettable: false, routing: [], routing_problem: null }],
    skills: [
      { id: "pack:imported/pdf-tools", name: "pdf-tools", description: "PDFs.", pack: "imported", state: "active", reason: "", path: "skills/pdf-tools/SKILL.md", privileged: [], provenance: { source: "~/Downloads/pdf-tools", kind: "folder", imported_at: 1761984000, digest: "" } },
    ],
    ignored: [],
    undo_import: { action: "import", name: "pdf-tools" },
  };
  const input = (extra: Partial<LibraryModelInput> = {}): LibraryModelInput => ({
    dataFolderOk: true, docs: [], agentTemplateLoaded: true, rulesFiles: [], skills: packSkillSummaries(library), agentSources: [],
    configTargets: [], configEditorSources: [], packLibrary: library, packError: null, canCopySkill: true, canForgetPack: true,
    canOpenHarness: true, canImportSkill: true, ...extra,
  });

  it("keeps import at the top of Packs and gives imported skills their source and verbs", () => {
    const [group] = topicGroups("packs", input());
    expect(group?.action).toBeUndefined();
    const row = group?.rows.find(r => r.name === "pdf-tools");
    expect(row?.desc).toBe("from ~/Downloads/pdf-tools · PDFs.");
    expect(row?.verbs.map(v => v.label)).toEqual(["Read", "Edit as my copy", "Routing…", "Re-import…", "Remove import", "Undo import"]);
    expect(row?.verbs[1]?.action).toEqual({ type: "copy", skill: "pack:imported/pdf-tools" });
    expect(row?.verbs[3]?.action).toEqual({ type: "reimport", source: "~/Downloads/pdf-tools" });
  });

  it("lets an import that stays behind a bundled skill be taken out, with no routing or copy", () => {
    const shadowedLibrary: PackLibrary = {
      ...library,
      skills: [{ id: "pack:imported/tdd", name: "tdd", description: "Mine.", pack: "imported", state: "shadowed", reason: "the bundle wins", path: "skills/tdd/SKILL.md", bundled_name: true, privileged: [], provenance: { source: "~/.claude/skills/tdd", kind: "folder", imported_at: 1761984000, digest: "" } }],
      undo_import: null,
    };
    const [group] = topicGroups("packs", input({ packLibrary: shadowedLibrary, skills: packSkillSummaries(shadowedLibrary) }));
    const row = group?.rows.find(r => r.name === "tdd");
    expect(row?.verbs.map(v => v.label)).toEqual(["Read", "Re-import…", "Remove import"]);
  });

  it("puts Undo remove on the imported pack's row once the last event is a removal", () => {
    const removed = { ...library, skills: [], undo_import: { action: "remove" as const, name: "pdf-tools" } };
    const [group] = topicGroups("packs", input({ packLibrary: removed, skills: [] }));
    expect(group?.rows[0]?.verbs.map(v => v.label)).toEqual(["Undo removal of pdf-tools"]);
  });

  it("offers nothing to import while the app cannot", () => {
    const [group] = topicGroups("packs", input({ canImportSkill: false }));
    expect(group?.action).toBeUndefined();
    expect(group?.rows.find(r => r.name === "pdf-tools")?.verbs.map(v => v.label)).toEqual(["Read"]);
  });
});

describe("renamedSkillMd", () => {
  // The fixtures of the backend's `rename_tests`: both sides must write the same bytes.
  it("rewrites the top-level name line only and keeps line endings", () => {
    const text = "---\r\nname: tdd\r\ndescription: d\r\nhooks:\r\n  name: nested\r\n---\r\nname: body\r\n";
    expect(renamedSkillMd(text, "my-tdd")).toBe("---\r\nname: my-tdd\r\ndescription: d\r\nhooks:\r\n  name: nested\r\n---\r\nname: body\r\n");
    expect(renamedSkillMd("---\nname: tdd\ndescription: Mine.\n---\n# Mine\n", "my-tdd")).toBe("---\nname: my-tdd\ndescription: Mine.\n---\n# Mine\n");
  });

  it("has nothing to rewrite without a plain name line", () => {
    for (const text of ["no frontmatter\n", "---\ndescription: d\n---\nname: body\n", '---\n"name": tdd\ndescription: d\n---\n']) {
      expect(renamedSkillMd(text, "x")).toBeNull();
    }
  });
});
