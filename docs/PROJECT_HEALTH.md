# Project health

Open **Overview → Project health**, drop a folder or type its full path, then choose **Inspect folder**. Dropping a folder only fills the field. The global setup remains the last check of enabled agents. Use **Check** to refresh global files and **Inspect again** to refresh the selected folder. **Update all** still targets the global setup.

## Reading the map

Select a source or an agent with a click, Enter or Space. A path indicates a candidate under the conventions below. An overlap means a project name also occurs in the global scan or in another project source for that agent. For a detected OpenCode 2 installation the comparison uses folder IDs. Otherwise it uses the declared name, matching the global scan. Inspect the paths to see which copies share the name. A global count combines a known rules file with distinct skill names found on disk.

Project rule counts use the complete text of the candidate files, including Markdown. Skill counts use names and descriptions. Both use Unicode characters. Compare these numbers within this view. The client may truncate, conditionally load, import, deduplicate or omit files.

The line comparison looks only at top-level `AGENTS.md` and `CLAUDE.md`. It flags matching short English instructions and possible direct opposites, preserving case in arguments. Repeated instructions across tools can be intentional. The first 12 matches are shown. Review the referenced lines in your editor. No raw rule text is returned.

## Scope of a check

The defaults below were checked against first-party documentation on 15 December 2026. A specific project can change those defaults. The selected folder is treated as the working directory. There is no repository discovery or parent walk.

| Client | Rule candidates | Skill candidates |
|---|---|---|
| [Codex](https://developers.openai.com/codex/guides/agents-md/) | A nonempty `AGENTS.override.md`, otherwise `AGENTS.md` | [`.agents/skills`](https://developers.openai.com/codex/skills/) |
| [Claude Code](https://code.claude.com/docs/en/memory) | `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`, direct `.claude/rules/*.md`. The AGENTS fallback in 2.1.277+ is modeled for this folder only. A standalone `@AGENTS.md` or `@./AGENTS.md` in the root Claude file adds the already scanned root file as a candidate. | [`.claude/skills`](https://code.claude.com/docs/en/skills) |
| [OpenCode 2](https://opencode.ai/docs/rules/) | `AGENTS.md` with `CLAUDE.md` as a compatibility fallback | [`.opencode/skills`, `.agents/skills` and `.claude/skills`](https://opencode.ai/docs/skills/) |
| [Antigravity](https://antigravity.google/docs/rules-workflows) | `AGENTS.md` and `GEMINI.md` at the root and under `.agents`, direct files in `.agents/rules` and `.agent/rules` | [`.agents/skills`](https://antigravity.google/docs/skills/) |

Only one directory level of `<name>/SKILL.md` is inspected. Loose files, custom roots, nested rules, rule triggers, external imports and per-session settings are outside this model. Files that cannot be read safely can make the check partial. The app neither executes a client nor installs anything in the selected folder.

## Limits

Up to 128 entries per listed directory, 128 KiB per file and 2 MiB in total. Overfull directories are skipped. The scanner rejects a linked root and skips links under it. A user-selected path can traverse aliases above the root. The home directory itself is refused. Clear, edit the path or leave the view to drop the results. No project history is written.
