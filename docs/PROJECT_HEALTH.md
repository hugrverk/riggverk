# Project health

Open **Overview → Project health**, drop a folder or type its full path, then choose **Inspect folder**. Dropping a folder only fills the field. The selected folder is the root of this inspection. Leave **Working folder** empty for a single level. Enter `apps/web` to check the root, `apps` and `apps/web` together. Use forward slashes on every platform. The global setup remains the last check of enabled agents. Use **Check** to refresh global files and **Inspect again** to refresh the selected folder. **Update all** still targets the global setup.

## Reading the map

Select a source or an agent with a click, Enter or Space. A path indicates a candidate under the conventions below. An overlap means a project name also occurs in the global scan or in another project source for that agent. For a detected OpenCode 2 installation the comparison uses folder IDs. Otherwise it uses the declared name, matching the global scan. Inspect the paths to see which copies share the name. A global count combines a known rules file with distinct skill names found on disk.

Project rule counts use the complete text of the candidate files, including Markdown. Skill counts use names and descriptions. Both use Unicode characters. Compare these numbers within this view. The client may truncate, conditionally load, import, deduplicate or omit files.

The comparison checks short English instructions across the scanned rule files. It preserves case in arguments and skips comments, fenced code and example headings. Each match points to both project-relative paths and line numbers. An agent is listed when both files are candidates for it. Intentional overrides and files used by different agents can produce matches. Review the referenced lines in your editor. The first 12 matches are shown. No instruction text is returned.

## Scope of a check

The defaults below were checked against first-party documentation on 23 December 2026. The map shows conventions for the selected path. Repository boundaries, settings and client versions can change the result. The app never searches above the selected root, scans sibling projects or discovers Git roots.

| Client | Rule candidates | Skill candidates |
|---|---|---|
| [Codex](https://developers.openai.com/codex/guides/agents-md/) | One file per level, from root to working folder. A nonempty `AGENTS.override.md` takes precedence there over `AGENTS.md`. | [`.agents/skills`](https://developers.openai.com/codex/skills/) |
| [Claude Code](https://code.claude.com/docs/en/memory) | `CLAUDE.md`, `.claude/CLAUDE.md`, `CLAUDE.local.md`, direct `.claude/rules/*.md`. By default, the AGENTS fallback applies across the chain when no Claude instruction file is present. A standalone `@AGENTS.md` or `@./AGENTS.md` in a CLAUDE.md includes its already scanned sibling. | [`.claude/skills`](https://code.claude.com/docs/en/skills) |
| [OpenCode 2](https://opencode.ai/docs/rules/) | `AGENTS.md` with `CLAUDE.md` as a compatibility fallback per level | [`.opencode/skills`, `.agents/skills` and `.claude/skills`](https://opencode.ai/docs/skills/) |
| [Antigravity](https://antigravity.google/docs/customization-discovery/) | `AGENTS.md` and `GEMINI.md` at each level and under `.agents`, direct files in `.agents/rules` and `.agent/rules` | [`.agents/skills`](https://antigravity.google/docs/skills/) |

With a complete scan, the OpenCode 2 panel shows priority among observed skill copies. It considers Claude compatibility folders, then shared agents folders, then native OpenCode folders. Within each group the global copy comes first and the deepest project copy wins. Explicit configuration can override that order. Other agents show overlaps without assuming which copy wins.

Only one directory level of `<name>/SKILL.md` is inspected. Loose files, custom roots, nested rules, rule triggers, external imports and per-session settings are outside this model. Files that cannot be read safely can make the check partial. The app neither executes a client nor installs anything in the selected folder.

## Limits

The working folder is relative, at most 16 levels and 512 UTF-8 bytes, with up to 128 bytes per component. Empty components, absolute paths, parent traversals and `.git` are refused. Scans allow up to 128 entries per listed directory and process up to 1,024 entries across those directories. Each file is limited to 128 KiB. All levels share one 2 MiB read budget. Overfull directories are skipped. The scanner rejects a linked root and skips links under it. A user-selected path can traverse aliases above the root. The home directory itself is refused. Clear, edit the path or leave the view to drop the results. No project history is written.
