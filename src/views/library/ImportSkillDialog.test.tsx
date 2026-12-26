import { invoke } from "@tauri-apps/api/core";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import type { ImportCandidate, SkillChoices, SkillImportPreview, SkillSummary } from "../../types";
import { ImportSkillDialog } from "./ImportSkillDialog";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

beforeAll(() => {
  // jsdom has no modal dialogs.
  HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) {
    this.setAttribute("open", "");
  };
});

afterEach(cleanup);

const HOSTILE = "---\nname: git-context\ndescription: d\nallowed-tools: Bash(git *)\n---\n# Heading\n<img src=x onerror=alert(1)>\nBranch: !`git branch`\n";

function candidate(extra: Partial<ImportCandidate> = {}): ImportCandidate {
  return {
    key: "0", kind: "folder", source: "~/Downloads/git-context", name: "git-context", description: "Git context.", license: "MIT", compatibility: "",
    files: [{ path: "SKILL.md", size: 120, executable: false, binary: false, problem: null }, { path: "scripts/run.sh", size: 20, executable: true, binary: false, problem: null }],
    omitted: [],
    flags: [
      { kind: "unicode", label: "hidden Unicode", detail: "1 invisible format character on lines 3" },
      { kind: "key", label: "allowed-tools", detail: "Bash(git *) · grants tool access without asking" },
      { kind: "shell", label: "! commands", detail: "line 8: Branch: !`git branch`" },
    ],
    problems: [], skill_md: HOSTILE, digest: "sha256:1", status: "new", collision: null, changes: [], ...extra,
  };
}

const SKILLS: SkillSummary[] = [{ id: "tdd", name: "tdd", description: "", path: "", group: "bundled", category: "", risk: "", targets: [], related: [] }];

function renderDialog(preview: SkillImportPreview, routingLines: string[] = [], skillChoices?: SkillChoices | null) {
  const onPreview = vi.fn(async () => preview);
  const onCommit = vi.fn(async () => ({ imported: ["git-context"], updated: [] }));
  const onDone = vi.fn();
  render(
    <ImportSkillDialog routingLines={routingLines} skillChoices={skillChoices} dropped={null} dragging={false} skills={SKILLS} onPreview={onPreview} onCommit={onCommit} onDone={onDone} onClose={() => {}} />,
  );
  const previewPath = async (path: string) => {
    fireEvent.change(screen.getByLabelText("Or give its path"), { target: { value: path } });
    fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    await screen.findByRole("group", { name: "Skills found" });
  };
  return { onPreview, onCommit, onDone, previewPath };
}

describe("ImportSkillDialog", () => {
  it("contacts GitHub only on Preview and never preselects a remote source", async () => {
    const url = "https://github.com/example/tools/tree/main/skills/demo";
    const source = url.replace("main", "a".repeat(40));
    const { onCommit, onPreview } = renderDialog({ candidates: [], problems: [], token: null, folder: "" });
    vi.mocked(invoke).mockResolvedValueOnce({
      candidates: [candidate({ source, name: "demo", flags: [], kind: "github" })],
      problems: [], token: "review", folder: "",
    });
    fireEvent.click(screen.getByRole("button", { name: "GitHub" }));
    fireEvent.change(screen.getByLabelText("GitHub repository or skill folder URL"), { target: { value: url } });
    expect(invoke).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Preview from GitHub" }));
    const skill = await screen.findByRole("checkbox", { name: "demo" });
    expect(skill).not.toBeChecked();
    expect(screen.getByText(source)).toBeInTheDocument();
    expect(invoke).toHaveBeenCalledWith("preview_github_skill_import", { url });
    expect(onPreview).not.toHaveBeenCalled();
    fireEvent.click(skill);
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await waitFor(() => expect(onCommit).toHaveBeenCalledWith("review", ["0"], {}, {}));
  });

  it("shows the flags first, the files and the SKILL.md as plain text, and imports the previewed copy", async () => {
    const { onPreview, onCommit, onDone, previewPath } = renderDialog({ token: "t1", candidates: [candidate({ omitted: [".git"] })], problems: [], folder: "~/.config/riggverk/packs/imported/skills" });
    await previewPath("~/Downloads/git-context");
    expect(onPreview).toHaveBeenCalledWith(["~/Downloads/git-context"]);
    const flags = screen.getByRole("list", { name: "Review findings for git-context" });
    expect(within(flags).getAllByRole("listitem").map(item => item.textContent)).toEqual([
      "allowed-tools · Bash(git *) · grants tool access without asking",
      "! commands · line 8: Branch: !`git branch`",
      "hidden Unicode · 1 invisible format character on lines 3",
    ]);
    const raw = screen.getByLabelText("SKILL.md of git-context");
    expect(raw.tagName).toBe("PRE");
    expect(raw.textContent).toBe(HOSTILE);
    expect(raw.querySelector("img, h1")).toBeNull();
    expect(screen.getByText(".git")).toBeInTheDocument();
    expect(screen.getByText("Import saves a copy in Library. Review file changes in Update before installing.")).toBeInTheDocument();
    const checkbox = screen.getByRole("checkbox", { name: "git-context" });
    expect(checkbox).not.toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(onCommit).not.toHaveBeenCalled();
    fireEvent.click(checkbox);

    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await waitFor(() => expect(onDone).toHaveBeenCalledWith({ imported: ["git-context"], updated: [] }));
    expect(onCommit).toHaveBeenCalledWith("t1", ["0"], {}, {});
  });

  it("keeps a bundled name by default with no routing line, and sends another name as a rename", async () => {
    const tdd = candidate({ name: "tdd", collision: "bundled", flags: [], description: "Use when reviewing code. More." });
    const { onCommit, onDone, previewPath } = renderDialog({ token: "t2", candidates: [tdd], problems: [], folder: "" });
    await previewPath("~/.claude/skills/tdd");
    expect(screen.getByRole("checkbox", { name: "tdd" })).not.toBeChecked();
    fireEvent.click(screen.getByRole("checkbox", { name: "tdd" }));
    const rename = screen.getByLabelText("Import as");
    expect(rename).toHaveValue("tdd");
    expect(screen.getByText(/^Keeps the name tdd: the bundled tdd stays in use until you pick Use mine… on its row\./)).toBeInTheDocument();
    expect(screen.getByText("A Use when line can be added after you pick Use mine… on its row.")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Add a routing line" })).not.toBeInTheDocument();
    fireEvent.change(rename, { target: { value: "my-tdd" } });
    // The dialog shows the SKILL.md that will be written: the name line changed, nothing else.
    const diff = screen.getByRole("group", { name: "SKILL.md of tdd as it will be written" });
    expect(diff.textContent).toContain("name: git-context");
    expect(diff.textContent).toContain("name: my-tdd");
    expect(screen.getByLabelText("SKILL.md of tdd").textContent).toBe(HOSTILE.replace("name: git-context", "name: my-tdd"));
    expect(screen.getByRole("checkbox", { name: "Add a routing line" })).toBeInTheDocument();
    fireEvent.change(rename, { target: { value: "tdd" } });
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    await waitFor(() => expect(onDone).toHaveBeenCalled());
    expect(onCommit).toHaveBeenCalledWith("t2", ["0"], { "0": "tdd" }, {});
  });

  it("explains the reserved name and Use mine when importing a skill whose bundled copy is disabled", async () => {
    const tdd = candidate({ name: "tdd", collision: "bundled", flags: [], description: "Use when driving tests. More." });
    const choices: SkillChoices = {
      disabled: [{ name: "tdd", source: "bundle", installed: false }],
      named_by: {},
      problem: null,
    };
    const { previewPath } = renderDialog({ token: "t-disabled", candidates: [tdd], problems: [], folder: "" }, [], choices);
    await previewPath("~/.claude/skills/tdd");
    expect(screen.getByRole("checkbox", { name: "tdd" })).not.toBeChecked();
    fireEvent.click(screen.getByRole("checkbox", { name: "tdd" }));
    expect(screen.getByText("new · bundled skill disabled, name reserved")).toBeInTheDocument();
    expect(screen.queryByText(/bundled tdd stays in use/)).not.toBeInTheDocument();
    expect(screen.getByText(/bundled tdd is disabled but reserves this name/i)).toBeInTheDocument();
    expect(screen.getByText(/Use mine… to enable your copy/i)).toBeInTheDocument();
    expect(screen.getByText("A Use when line can be added after you pick Use mine… on its row.")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox", { name: "Add a routing line" })).not.toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Import as"), { target: { value: "my-tdd" } });
    expect(screen.getByRole("checkbox", { name: "Add a routing line" })).toBeInTheDocument();
  });

  it("sends selected routing edits and previews the renamed skill", async () => {
    const candidates = [candidate({ key: "0", name: "tdd", collision: "bundled", description: "Use when reviewing code. More." }), candidate({ key: "1", name: "existing", description: "", flags: [] }), candidate({ key: "2", name: "plain", description: "", flags: [] })];
    const { previewPath, onCommit } = renderDialog({ token: "routing", candidates, problems: [], folder: "" }, ["- Old: `existing`."]);
    await previewPath("~/skills");
    fireEvent.click(screen.getByRole("checkbox", { name: "tdd" }));
    fireEvent.change(screen.getByLabelText("Import as"), { target: { value: "my-tdd" } });
    const proposed = screen.getAllByRole("checkbox", { name: "Add a routing line" })[0]!;
    expect(proposed).not.toBeChecked();
    fireEvent.click(proposed);
    expect(screen.getByText("- Reviewing code: `my-tdd`.")).toBeInTheDocument();
    fireEvent.click(screen.getAllByRole("checkbox", { name: "Add a routing line" })[1]!);
    fireEvent.click(screen.getByRole("button", { name: "Import 3" }));
    await waitFor(() => expect(onCommit).toHaveBeenCalledWith("routing", ["0", "1", "2"], { "0": "my-tdd" }, { "0": "Reviewing code", "1": null }));
  });

  it("lists refused skills with the reason and no checkbox to tick, and shows the diff of an import in place", async () => {
    const refused = candidate({ key: "1", name: "Bad_Name", status: "refused", problems: ["the name does not follow the Agent Skills rule"], flags: [], skill_md: "" });
    const update = candidate({ status: "update", flags: [], changes: [{ path: "SKILL.md", change: "changed", before: "one\n", after: "two\n" }] });
    const { previewPath } = renderDialog({ token: "t3", candidates: [update, refused], problems: ["~/x: no SKILL.md in it"], folder: "" });
    await previewPath("~/Downloads/repo");
    expect(screen.getByRole("checkbox", { name: "Bad_Name" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "git-context" })).not.toBeChecked();
    expect(screen.getByText("the name does not follow the Agent Skills rule")).toBeInTheDocument();
    expect(screen.getByText("~/x: no SKILL.md in it")).toBeInTheDocument();
    expect(screen.getByText(/update · replaces the import in place/)).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "SKILL.md against the import in place" })).toBeInTheDocument();
  });

  it("selects only new checked copies with no indicators and invalidates a stale preview", async () => {
    const candidates = [
      candidate({ flags: [], name: "ordinary", description: "Use when testing code." }),
      candidate({ flags: [], key: "1", name: "incomplete", digest: "" }),
      candidate({ key: "2", name: "scripts", flags: [{ kind: "risk", label: "Network request", detail: "guide.md" }] }),
    ];
    const { previewPath, onCommit } = renderDialog({ token: "check", candidates, problems: [], folder: "" });
    await previewPath("~/collection");
    expect(screen.getByRole("checkbox", { name: "ordinary" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "incomplete" })).toBeDisabled();
    expect(screen.getByRole("checkbox", { name: "scripts" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Add a routing line" })).not.toBeChecked();
    fireEvent.change(screen.getByLabelText("Source path"), { target: { value: "~/other" } });
    expect(screen.queryByText("ordinary")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(onCommit).not.toHaveBeenCalled();
  });

  it("shows a change of the execute bit alone, with no diff to read", async () => {
    const update = candidate({
      status: "update",
      flags: [],
      changes: [{ path: "scripts/run.sh", change: "changed", before: "same\n", after: "same\n", executable_before: true, executable_after: false }],
    });
    const { previewPath } = renderDialog({ token: "t5", candidates: [update], problems: [], folder: "" });
    await previewPath("~/Downloads/repo");
    expect(screen.getByText("scripts/run.sh · changed")).toBeInTheDocument();
    expect(screen.getByText("Executable: yes → no")).toBeInTheDocument();
    expect(screen.queryByText("Binary or too large to show.")).not.toBeInTheDocument();
  });

  it("keeps the backend's refusal in the dialog and asks for a new preview", async () => {
    const { onCommit, previewPath } = renderDialog({ token: "t4", candidates: [candidate({ flags: [] })], problems: [], folder: "" });
    onCommit.mockRejectedValueOnce(new Error("the skill or the import in place changed since the preview; preview it again"));
    await previewPath("~/Downloads/git-context");
    fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("changed since the preview");
    expect(screen.getByRole("button", { name: "Import" })).toHaveAttribute("aria-disabled", "true");
  });
});
