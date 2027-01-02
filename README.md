# Riggverk

Riggverk is a desktop app for macOS and Linux. Choose the rules, skills and helper agents you want to share across coding tools. Riggverk shows a file plan before it updates your agents.

- **One setup for every agent.** Codex, OpenCode, Claude Code and Grok Build desktop (formerly Cursor) start enabled. Turn on GitHub Copilot CLI, Pi, Kilo Code, Google Antigravity or Grok Build CLI in Settings. Each tool receives the files it supports. Claude Code and Codex receive no Playwright MCP entry.
- **Two support tiers.** Claude Code, Codex, Google Antigravity and OpenCode are primary, the agents Riggverk checks and fixes first. The Grok Build desktop app, GitHub Copilot CLI, Pi, Kilo Code and the Grok Build CLI are best effort, which means they are supported but new versions of them are checked later. The tier is a label: it changes neither which agents are on by default nor what the app writes.
- **You decide what is written.** Cards say what is up to date, what can be updated and what needs your decision, and the History lists every update.
- **Mouse or keyboard.** A desktop UI with a sidebar of agents and a keyboard shortcut for every action.

![Riggverk's Overview: the base, your refinements and packs flowing into each agent, with what is up to date and what is ready to update](docs/images/overview.png)

The repository contains the application and its canonical bundled workspace. Installed workspaces and harness files are downstream user-owned data.

## Repository layout

- `src/` - React and Vite frontend (shell, keyboard layer, pages, Library).
- `src-tauri/` - trusted filesystem operations, native integrations, validation, backups, and Tauri commands.
- `resources/default-workspace/` - canonical bundled workspace content (the only source for installs).
- `scripts/` - repository checks, generators, contract guards, and release verification.
- `docs/` - workspace contract, security model, release and smoke checklists.

The workspace folder lives at `~/.config/riggverk` unless a custom folder saved by an earlier version is still in use or `RIGGVERK_WORKSPACE_PATH` overrides it. It is the app's data folder and holds no copy of the bundle: only the app's state (`.riggverk/`) and your personal docs (`docs/context/`). It is valid by its own state, never by bundle files in it, and the first write that needs it creates it (nothing does at launch).

## Install

Releases are on [GitHub Releases](https://github.com/hugrverk/riggverk/releases/latest); `SHA256SUMS` lists the checksums of every download.

**macOS** (13.3 or later): a disk image and a zip of the same universal app (Apple silicon and Intel). Open `Riggverk-v<version>-macOS.dmg` and drag Riggverk to Applications (or unzip `Riggverk-v<version>-macOS.zip` and move `Riggverk.app` to `/Applications`), then open it. The app is ad hoc signed and not notarized, so macOS stops the first launch. After that first attempt, open System Settings, Privacy & Security, and choose Open Anyway next to the message about Riggverk. Riggverk replaces the app's earlier build under its previous name; moving over from it (settings and backups carry over) is described in `docs/RELEASE.md`.

**Linux** (x86_64, glibc 2.35 or newer, such as Ubuntu 22.04 and Fedora 36 or later; needs WebKitGTK 4.1): an AppImage, a deb and an rpm of the same build.

- AppImage: `chmod +x Riggverk-v<version>-linux-x86_64.AppImage` and run it. Keep it in a folder of your own that only you can write to (such as `~/Applications`, not `/tmp`): it updates itself in place.
- deb: `sudo apt install ./Riggverk-v<version>-linux-amd64.deb`. rpm: `sudo dnf install ./Riggverk-v<version>-linux-x86_64.rpm`. Both install `riggverk` and pull in WebKitGTK. A package install tells you when a new version is out, but never asks for an administrator password: install the next package the same way.

## Command line

The same executable answers two read-only questions from a terminal, without opening a window:

- `riggverk status` prints the installation summary and one line per surface; `riggverk status --json` prints the same status as JSON.
- `riggverk check` prints the summary and exits with 0 when everything is current, 1 when something is to install, update or decide, and 2 when the status is unavailable or an error occurred.

A mistyped subcommand prints the usage and exits with 2. Both change nothing: no file in your home folder, the data folder or the backup folder is created, changed or removed, no updater starts and no network request is made. Comparing a Codex config can use a folder in the system temp folder, which is removed again. If Riggverk still has to move its app data from an earlier version, they say so and exit with 2: open the app once first.

They read the same environment variables as the app (`RIGGVERK_WORKSPACE_PATH`, `CODEX_HOME`, `XDG_CONFIG_HOME`, `PLAYWRIGHT_BROWSERS_PATH` and the others the docs name). The app sees the environment it was started with, and a terminal may hold other values, so the two can then give different answers for the same machine.

The executable is `/Applications/Riggverk.app/Contents/MacOS/riggverk` on macOS, `riggverk` after a deb or rpm install, and the AppImage file itself. Windows builds print nothing to a console.

## Upgrading from earlier versions

<!-- residue-allow-begin: the upgrade notes name the identifiers of earlier releases -->

Releases before the Riggverk rename used other technical names. An install made under them keeps working and is carried over without any action:

- The data folder `~/.config/agent-workspace` is read in place and nothing moves at launch. It counts as Riggverk's only when it holds a `.agent-workspace/` or `.riggverk/` state folder; a folder of that name without one belongs to another tool and is left alone (Riggverk starts fresh in `~/.config/riggverk`). The first write (an install, a saved personal doc, a kept choice) renames it to `~/.config/riggverk`. If both folders exist, `~/.config/riggverk` is used and the old one is left alone and reported in the workspace diagnostics; nothing is merged. A custom folder saved by an earlier version is never moved.
- The `.agent-workspace/` state folder inside a data folder becomes `.riggverk/` the same way (ownership records, "leave as is" and "keep mine" choices keep applying).
- Rules blocks between `AGENT-WORKSPACE BASE` markers are recognized. The next update rewrites them with `RIGGVERK BASE` markers and keeps the text outside the block byte for byte. A block you edited stays a conflict, as before.
- `AGENT_WORKSPACE_PATH` and `AGENT_WORKSPACE_BACKUP_DIR` still work as aliases of `RIGGVERK_WORKSPACE_PATH` and `RIGGVERK_BACKUP_DIR`; the new name wins when both are set.
- Rolling back a transaction made before the move maps the old folder onto the new one. It is refused, with a message, if a folder under the old name exists again next to the new one.
- Quit any older Riggverk (or the app under its earlier name) before the first launch of this version: the move is a rename, and an older app that writes during it can leave a mixed layout.
- Tools, editors and scripts of your own that mention `~/.config/agent-workspace` must be pointed at `~/.config/riggverk` after the move.
- Going back to an older version after the move is not supported: it looks for the old folder, finds none and starts as a fresh profile. To go back by hand, quit Riggverk, rename `~/.config/riggverk` to `~/.config/agent-workspace` and the `.riggverk/` folder inside it to `.agent-workspace/`; rules files that were rewritten with `RIGGVERK BASE` markers are not recognized by an older version, so restore them from the backups folder (`backups/setup/<transaction id>/`) if you need them as they were.

<!-- residue-allow-end -->

## Development

Requirements:

- Node.js 22 (the version pinned in `.github/workflows/ci.yml`; Vite 8 needs 20.19+ or 22.12+) and npm 10+
- Rust via rustup: `rust-toolchain.toml` pins 1.97.1, the version the CI workflows also pin
- Python 3.11 or newer (the release check uses `tomllib`) and Bash for the generators, merge scripts, and release check

```bash
npm ci
npm run tauri dev     # the app
npm run dev           # browser only: Vite on :1420, no Tauri backend
npm run tauri build
```

`npm run tauri build` from a shell without a terminal (a background job, an agent, CI) can fail in `actool` with "Bad file descriptor": the Icon Composer icon needs stdin open. Put a shim first on `PATH`, as `scripts/release.sh` does: a script named `actool` containing `exec xcrun actool "$@" </dev/null`.

Browser-only visual QA: open `http://localhost:1420/?mock=<scenario>` while `npm run dev` runs. `main.tsx` swaps in `src/dev/mockBackend.ts` (dev builds only). Scenarios: `default`, `conflict`, `fresh`, `error`, `empty`, `update` (app updates on, a new version on offer); `&theme=light|dark|system` sets the appearance; `&light=unserved` leaves Copilot and Pi without a skills folder (turn them on in Settings first).

Release verification:

```bash
./scripts/release-check.sh
```

Do not claim a release check passed unless it was run and completed successfully. See `docs/RELEASE.md`. Recipes for changing skills, agents, rules, harnesses and bundled files, and what each gate step guards: [docs/MAINTAINING.md](./docs/MAINTAINING.md).

Releases are cut locally: `./scripts/release.sh prepare` (CalVer version, notes draft, release PR) and `./scripts/release.sh publish` (build, ad hoc sign, zip, GitHub release). See `docs/RELEASE.md`.

## Workspace ownership

1. The source repository.
2. Bundled defaults under `resources/default-workspace/` (packaged read-only with the app).
3. The user-owned data folder (app state and personal docs; no copy of the bundle).
4. Harness-native files under each tool's documented home directory.

**Install or Update** reviews changes to agent files. Choose **Update all** in the top bar (or `u` on the Overview) for everything, or **Update** (`u`) on an agent page for that agent. The app computes a plan, shows every create, update, remove, and conflict row, and writes nothing until you press **Apply** (`y`); Enter never applies. **Preview** (`p`) has no apply path; **Cancel** (`n`) or Escape cancels. A backup and a rollback-capable transaction are recorded before the first write; **Undo last update…** (`z`, or `:rollback`) restores the last transaction after a dry run and a confirm, and History offers the same for the newest completed update.

Every harness file is installed from the packaged bundle, and the Library and health checks read it too. The app keeps no copy of the bundle in the data folder: the Workspace folder cell on the Overview reads **Up to date**, or `N old copies to remove` while copies from earlier releases remain. Those are removed only through the reviewed update of the workspace folder (Update all or `:update workspace`, then `y`; one transaction with backups; `z` restores them), and only when their bytes prove they are the app's. An edited copy, or any file not provably the app's, is left in place and listed as a manual step, never a conflict. Your notes, `.riggverk/` and `docs/context/` are never touched. See `docs/WORKSPACE_CONTRACT.md` for the contract.

## Project health

Choose **Overview → Project health** and select a project root. Add an optional working folder such as `apps/web` to check the chain from the root to that folder. Each primary agent shows the rule files it could read, skipped alternatives and skill names shared with other folders or the global setup. Review repeats and possible contradictions by file and line. [Scope and limits](docs/PROJECT_HEALTH.md).

## Skills

Open **Library → Packs** to choose individual workflows or switch presets. **Base only** selects everyday workflows. **Standard** adds Frontend, Delivery and selected Specialist groups. **All bundled** selects every bundled workflow. Upgrades keep your choices. The Library shows current counts and accounts for personal skills that replace bundled names.

| Pack | Standard selection |
|---|---|
| Riggverk Base | Everyday workflows, including frontend design and explicit interviews with `grill-me` |
| Frontend | Accessibility, screenshot, browser and journey checks |
| Delivery | CI, pull requests, release notes and reporting |
| Specialist | Research, design, data, security, context and handoff. **All bundled** also includes `agent-integrity-audit`, `delegate`, `orchestrate`, `retro`, `tdd`, `reverse-engineering` and the adversarial group. |
| Personal packs | Presets preserve your choices |

Select an agent on the pack map and expand **Context health** to compare presets, see the largest entries and check a draft against your saved selection. The estimate counts characters in selected names and descriptions before client limits. A test budget applies only to that comparison. It stays in the Packs view and never changes an agent setting. Check the client for actual session usage.

For an enabled primary agent with a complete scan and no pending selection, expand **Client evidence**. Paste only skill names, one per line, or the supported skills excerpt from Codex or Claude Code. Never paste full prompts, configurations or secrets. **Installed** counts global names on disk. **Matched** counts names shared with the selection or scan. **Global matches** also requires a reported user source or a path that matches a scanned global copy. A match cannot establish which skill ran. Unknown names count toward the total outside the comparison and stay hidden.

Expand **Matched skills** to compare sources and descriptions. Claude description coverage is an estimate based on token counts. Codex descriptions are compared with the available catalog text. An explicit-only skill in Codex, Claude Code or Grok Build can be absent by design when its only installed copy is current and managed. Missing names in a partial excerpt alone are no reason to reinstall.

**Review selection** shows the draft. **Save and preview** saves the choices and opens the file review. Cancelling there leaves the new choices in place. Use **Discard selection** before saving to drop a draft.

The optional **Reverse Engineering** group documents or compares authorized local artifacts from manifests, resources and supplied observations. Use `$reverse-engineering` in Codex or `/reverse-engineering` in Claude Code and Grok Build. Other clients require an explicit request. The workflow stays offline and never executes the artifact. Standard excludes this group. Existing profiles keep their saved exclusions, so review the selection before applying an upgrade.

In **Library → Packs → Specialist → Agent Integrity**, enable `agent-integrity-audit` for a read-only, offline review of an agent's work. Supply the original request, a diff or revision range, and any redacted verification evidence. Use `$agent-integrity-audit` in Codex or `/agent-integrity-audit` in Claude Code and Grok Build. Other clients require an explicit request by name. Standard leaves it off. Existing profiles keep their saved exclusions.

The audit checks scope, lost behavior, weakened tests, changes to instructions and claims about completed checks. It reports evidence and gaps without assigning intent or running project code. Cross-model review requires a separate request to delegate and an available offline reviewer from another model family.

The bundled catalog is listed in [SKILLS.md](resources/default-workspace/docs/SKILLS.md). `retro`, `grill-me`, `orchestrate` and the adversarial skills run only when you ask for them, by slash command or in plain words (they are not in the routing rules).

```text
skills/<skill>/SKILL.md
skills/<group>/<skill>/SKILL.md
```

One optional group level is supported; deeper nesting is invalid. Every harness installs the canonical `SKILL.md` byte for byte; there are no generated per-harness copies. Text meant for one harness sits at the end of the file under `## Harness notes` (`### Claude Code`, `### Codex`, `### OpenCode`, `### Cursor`, `### Light harnesses`), and `python3 scripts/check-skill-routing.py` validates the structure.

Installed layout is flat and holds the whole skill directory: `<skills-folder>/<skill-name>/SKILL.md` plus the skill's supporting files at their relative paths. Skills are one surface for all harnesses and are installed into the folders the enabled harnesses read: Claude Code `~/.claude/skills`, Codex `~/.agents/skills` (`$CODEX_HOME/skills` with a customized `CODEX_HOME`), and `~/.agents/skills` for OpenCode, Cursor, Kilo or Grok when neither of those is wanted already. Copilot and Pi read `~/.agents/skills` and no other shared folder, so enabling either adds it; Kilo reads both shared folders. Grok Build CLI can discover Claude skills through compatibility. Its duplicate priority is unverified. With Codex enabled and a customized `CODEX_HOME` the isolation wins: Copilot and Pi are then reported as unserved and nothing is installed for them. Google Antigravity uses `~/.gemini/config/skills` across App, IDE and CLI. Its [App and CLI](https://antigravity.google/docs/skills/) can also discover `~/.agents/skills`. Riggverk shows the fallback in diagnostics and keeps installing into Antigravity’s own folder for IDE support. Switching it off removes Riggverk’s copies there through the same reviewed plan. The app's copies from older versions in `~/.config/opencode/skills`, `~/.cursor/skills`, `$CODEX_HOME/skills` and `~/.gemini/antigravity-cli/skills` are removed on update through the same reviewed plan; an edited copy and your own files stay.

An edited skill or agent file is a conflict Install leaves alone. Resolve it from the harness page: `d` shows the diff against the bundled file, `b` replaces your file by the bundled one after a review (`y` applies, `n` cancels; your file is backed up first and `z` rolls it back), `m` keeps your version (recorded in `.riggverk/kept-files.json`; the app never writes the file and says when a bundled update is waiting) or hands it back, `c` marks the next one, and `:resolve diff|bundled|mine|manage` does the same by name.

All skills support the central harnesses and the light tier. The skills surface is not gated by target toggles. To turn a skill off for every harness, use **Disable** on its row in Library → Skills or `:disable <names…>` (recorded in `.riggverk/disabled-skills.json`): the next Update removes the copies the app installed, with a backup (`z` restores them), and leaves the routing lines that name it out of the rules block; an edited copy stays. **Enable** or `:enable <names…>` installs it again. How much agents comment code is one choice for every harness, under Library → Rules → **Code comments**: **Harness default** adds nothing, **Minimal** and **Off** add a `## Code comments` section after the base's Scope section (recorded in `.riggverk/comment-policy.json`); the next Update changes the rules, with a diff and undo. How agents word their answers is one choice too, under Library → Rules → **Answer style**: **Harness default** adds nothing, **Plain** adds a `## Answer style` section after the base's Communication section (recorded in `.riggverk/answer-style.json`) that asks for the answer first, short active sentences and numbered steps; a repository's own rules still win. How agents put the decisions that are yours is a third choice, under Library → Rules → **Decisions**: **Harness default** adds nothing, **As questions** adds a `## Decisions` section after the Answer style section, or after Communication without one (recorded in `.riggverk/decision-style.json`), that asks agents to put such a decision as a question with the recommended answer first, through the harness's question tool when it has one. Deprecated Riggverk skills are matched against bundled reference snapshots: identical managed copies are removed after backup, diverged and unknown copies are preserved.

## Rules

Rules files are merge-managed. Install writes the shared base (`templates/global-agent-rules.md` plus a harness appendix, composed under `templates/sync/`) between `BEGIN RIGGVERK BASE` and `END RIGGVERK BASE` markers; everything outside the markers is yours and is kept byte-for-byte. Add refinements below the block; they override the base.

In **Library → Rules**, edit refinements and expand **Rules health**. Select a match to jump to the draft line. The local check compares simple English instructions with earlier lines and flags exact repeats and possible direct contradictions. It shows up to eight matches and skips large files. Intentional overrides can be valid. The check never sends text to a model or changes your draft.

Targets: Codex `$CODEX_HOME/AGENTS.md` (default `~/.codex/AGENTS.md`), OpenCode `$XDG_CONFIG_HOME/opencode/AGENTS.md` (default `~/.config/opencode/AGENTS.md`), Claude Code `~/.claude/CLAUDE.md`, and for the light tier GitHub Copilot `~/.copilot/copilot-instructions.md`, Pi `~/.pi/agent/AGENTS.md`, Kilo Code `$XDG_CONFIG_HOME/kilo/AGENTS.md` (default `~/.config/kilo/AGENTS.md`) and Google Antigravity `~/.gemini/AGENTS.md` (at most 24,000 bytes, which the app never passes; `~/.gemini/GEMINI.md` is not touched). Grok Build CLI can read Claude Code's `~/.claude/CLAUDE.md` through Claude compatibility. Its page shows `shared` while Riggverk manages that block and `none` otherwise. Riggverk leaves your [Grok rules](https://docs.grok.com/build/features/project-rules) in `~/.grok/` untouched. Cursor User Rules stay a manual copy of `templates/cursor/user-rules.md`.

An edited block or a pre-existing file without markers is a conflict: Install leaves it alone. Resolve it with a diff, **Merge in updates…** (current base becomes the managed block, your changed sections move below it; previewed and backed up), or **Keep mine** (Riggverk never writes the file). Harness pages expose these as `d` diff, `v` merge in updates, `m` keep mine, and `:rules`. Details and the full plan table are in `docs/WORKSPACE_CONTRACT.md`.

## MCP

OpenCode and Cursor get the named Playwright MCP entry (see their rows under Harness ownership). The light tier gets one `playwright` entry in the MCP file its harness reads: GitHub Copilot `~/.copilot/mcp-config.json` (key `mcpServers`; the CLI and VS Code both read it), Pi `~/.pi/agent/mcp.json` (`mcpServers`) and Kilo Code `kilo.jsonc` (else an existing `kilo.json`) in `$XDG_CONFIG_HOME/kilo` (default `~/.config/kilo`; key `mcp`). Google Antigravity gets it in `~/.gemini/config/mcp_config.json` (`mcpServers`). The target `kilo_mcp` is off by default because that file is Kilo's main config and may hold provider keys; `antigravity_mcp` is off by default too. Grok Build CLI gets it as the `[mcp_servers.playwright]` table in `~/.grok/config.toml`, edited in place with every other byte kept; the target `grok_mcp` is off by default because that file may hold `api_key`. Even with this target off, the CLI can discover Playwright through [Cursor compatibility](https://docs.grok.com/build/features/mcp-servers). Run `grok inspect` locally to check active rules and server sources.

The entry runs `npx --prefix <npx-prefix> -y @playwright/mcp@0.0.83 --browser chrome --isolated --no-webmcp` with the shared browser cache in `PLAYWRIGHT_BROWSERS_PATH`: the system Google Chrome in a profile kept in memory (no Playwright Chromium download), and no tools registered by a page (WebMCP, on by default in Playwright MCP since 0.0.81). It starts npx through `/bin/sh` from `<playwright-output>`, an owner-only `playwright-output` folder in the app data folder, and `<npx-prefix>` is an empty, owner-only `npx-prefix` folder next to it. So npx never uses the `.npmrc`, the `node_modules` or the `node_modules/.bin` (a `sh` or `node` there included) of the repository the agent runs in, any of which could run code as the server starts. A client that sends no MCP roots gets `playwright-output` as the server's working folder, so screenshots and other files the server saves land there, not in your project. The OpenCode and Cursor entries pass the same three flags, and no entry uses a config file. One that 2026.12.1 or earlier installed (`~/.config/playwright-mcp/config.json`) is removed, with a backup, at the next Update of the OpenCode config once no config names it. Pi does not declare the tools of an MCP server to the model by default (`exposure` `codemode`); the entry leaves that choice to you, and the Pi page says so.

Only that entry is written. The file is read and written as strict JSON: your other servers keep their values and their order, and a file with comments, a trailing comma or a byte order mark is refused with zero mutation and a plain reason (it never quotes the file). An entry named `playwright` that is not the managed one is yours and is left as is. A new file is owner-only. Uninstall never deletes an MCP file. Details are in `docs/WORKSPACE_CONTRACT.md` and `docs/SECURITY_MODEL.md`.

## Agents

Shared semantic bodies live under `agent-specs/`; `scripts/generate-agent-adapters.py` composes the harness-native adapters. See [Agents](docs/WORKSPACE_CONTRACT.md#agents) for the names provided for each harness:

- OpenCode: Markdown agents under `agents/` (`architect` is the primary agent). `inspector` and `verifier` can be run directly with `@`; the other subagents are hidden from `@` and reached through delegation.
- Claude Code: subagents under `templates/claude/agents/`. Each pins a model in its `*.header.yaml` (`haiku` for `repo-scout`, `sonnet` for the others), so the read-only helpers stay cheap and behave the same whatever model the main session runs. To change one, edit its `model:` (`inherit` uses the session's model) and regenerate the adapters.
- Codex: TOML agents under `templates/codex/agents/`.
- Cursor: agents under `templates/cursor/agents/`.

Generated adapters must stay current with their sources; repository checks fail on drift.

## Harness ownership

Two splits apply to each harness. The central harnesses (Codex, OpenCode, Claude Code, Cursor) are on by default and have their own setup code; the light tier is opt-in and described by `metadata/light-harnesses.json`. The support tier (primary or best effort, see the introduction) is separate from that split.

- **OpenCode**: composed rules, native agents, skills, managed config keys (including `lsp: true` for the built-in language servers of OpenCode 1.x), `tui.json` (read by OpenCode 1.x only), and the named Playwright MCP entry. User provider blocks, unrelated MCP entries, and unknown keys are preserved. A value you set yourself for one of the managed keys is replaced: the review lists each such key with its value now and the one it becomes, the previous file is kept in the install's backup, and Uninstall keeps the file and takes Riggverk's values out of it again: a value it added is removed, and a value of yours it replaced comes back while that backup still proves it (`$schema` stays). A main model an override wrote goes the same way at the next Update after you clear the override. The supported runtime is **OpenCode 1.x** (npm `opencode-ai` or `anomalyco/tap/opencode`). OpenCode 2.x, which Homebrew core's `opencode` installs, is compatible (tested with 2.6.6): it reads the 1.x config the app writes and converts it in memory, and the app writes only the 1.x format. On OpenCode 2.6+, the bundled policy asks before loading each new version of an MCP server skill. Local skills keep their existing permissions. OpenCode 3.x and later are unsupported. Details, what differs on 2.x and the LSP opt-outs are in `resources/default-workspace/docs/OPENCODE_CONFIG.md`.
- **Codex**: rules, TOML agents, skills, and allowlisted config defaults in `$CODEX_HOME/config.toml` (default `~/.codex/config.toml`). `approval_policy`, `approvals_reviewer`, `sandbox_mode`, and `apps._default.*` follow the template; the Codex page shows a key that differs as a decision: **Keep mine** (`m`, asks first) keeps your value (recorded in `.riggverk/config-preferences.json`; the other keys keep following the template, and **Hand back** returns it), and **Use Riggverk defaults** (`b`) previews the exact key changes, then `y` writes only the keys that differ, with a backup. `model` and `model_reasoning_effort` are yours: never written, overwritten, or reported as drift. Riggverk sets no model; your agent's own default applies. The `codex_config` target is off by default; the posture check reads named keys of `config.toml` whatever the target says, in memory only. A non-empty `AGENTS.override.md` makes Codex ignore `AGENTS.md`; Codex health warns about it. Legacy app-shaped profile selectors and tables are removed during migration only. Skills install to `~/.agents/skills` (`$CODEX_HOME/skills` with a customized `CODEX_HOME`); the app's older copies in `$CODEX_HOME/skills` are removed on update, and diverged copies stay.
- **Claude Code**: rules, subagents, and skills. With the `claude_config` target on (off by default), Install also sets `attribution.commit` and `attribution.pr` to `""` in `~/.claude/settings.json`, which hides Claude Code's `Co-Authored-By` commit trailer and its "Generated with Claude Code" pull request line; every other key of the file keeps its value and its place. The file is read as strict JSON only while one of the two targets below is on or Riggverk still has values in it: a file with comments or a trailing comma is refused unchanged, and attribution you set yourself (custom text, `attribution: false`, `includeCoAuthoredBy`, or `""` that Riggverk did not write) is left as it is. The setting is not applied while `CLAUDE_CONFIG_DIR` is set, and a project's `.claude/settings.json` or managed settings can still override it. With the `claude_skill_overrides` target on (off by default), Install also sets `skillOverrides.<name>` to `"name-only"` for the on-request skills (`grill-me`, `retro`, `orchestrate` and the three `adversarial-*` skills), only where the key is absent, so Claude Code lists them by name only; such a skill still starts when you ask for it in words. Once a target is off, the next Update removes exactly the values Riggverk wrote for it (the `Co-Authored-By` trailer then comes back), and uninstall removes both; a value you changed stays. Claude health never reads the file. Authentication, trust state, caches, and user-scoped MCP credentials stay Claude-managed and are not read or written. The posture check reads named keys of `~/.claude/settings.json` in memory only, whatever the target says (see Security posture check in `docs/WORKSPACE_CONTRACT.md`).
- **Grok Build desktop** (formerly Cursor; best effort; it still reads `~/.cursor/`): global agents, skills, and the named Playwright MCP entry in `~/.cursor/mcp.json`, via native Rust operations. Bundled [subagents](https://docs.grok.com/build/agents-window/subagents) inherit the parent model by default. User Rules and Auto Review stay manual; the posture check reads two keys of `~/.cursor/sandbox.json`, in memory only. Project `.cursor/*`, project agents, project MCP, `.cursorignore`, and `AGENTS.md` are never written.
- **GitHub Copilot, Pi, Kilo Code** (the light tier, off by default; best effort): the rules block in the file listed under Rules, the Playwright MCP entry in the file listed under MCP, and skills in the shared folders above. Nothing else in `~/.copilot`, `~/.pi` or `~/.config/kilo` is written; the posture check reads the `permission` key of Kilo's config file in memory only, and nothing of Copilot or Pi. Pi reads one context file per folder: a plan refuses while `AGENTS.override.md` masks the file, or when it would create `AGENTS.md` beside a `CLAUDE.md` (Pi would stop reading that one). Kilo loads one global rules file, so creating its file stops Kilo reading `~/.claude/CLAUDE.md`; the review and the page say so. Their pages show the CLI version, the rules file, the Playwright MCP entry and whether the bundled skills are installed where each one reads. The only call made to these CLIs is `<cli> --version` (bounded, parse-only). None of them is on a Finder-launched app's `PATH` when installed through nvm, so the highest version folder of `~/.nvm/versions/node` that has the CLI is used; a CLI installed anywhere else is reported as not on `PATH`, and the app has to be started from a shell where it runs. Skill discovery checked against Copilot CLI 1.0.129, Pi 1.10.0 and Kilo 7.10.0. `COPILOT_HOME` and `PI_CODING_AGENT_DIR` are not followed; `XDG_CONFIG_HOME` is, for Kilo.
- **Google Antigravity** (light tier, off by default; primary; CLI `agy`): the rules block in `~/.gemini/AGENTS.md`, the Playwright entry in `~/.gemini/config/mcp_config.json` (target off by default) and skills in its own `~/.gemini/config/skills`. `~/.gemini/antigravity-cli/skills`, which only the CLI reads, is read to show what the CLI loads, and an update removes the app's copies that older versions put there. Nothing else in `~/.gemini` is written or read. Its paths were checked on 2026-11-23 on macOS arm64 against CLI `agy` 1.5.15 and App 2.34.0 (the App through an agent session); the IDE and Linux follow Antigravity's documentation. Its page names the `agy` version the paths were checked with and warns when the installed `agy` is older.
- **Grok Build CLI** (light tier, off by default; best effort; `grok`): shared skills and an optional Playwright entry in `~/.grok/config.toml`. Claude compatibility may load the shared rules block. Riggverk checks `~/.grok/skills` for duplicates and leaves native rules, agents and model settings alone. It uses default paths and warns when `GROK_HOME` is set. [Desktop, CLI and Grok 5 Beta checks](docs/CLIENT_VALIDATION.md#grok-build-desktop-cli-and-grok-5-beta) are manual.

## Application surfaces

The sidebar lists Overview, the enabled agents, History, Library and Settings. The digit keys are fixed and do not move when an agent is turned off: `1` Overview, `2`-`5` the primary agents Codex, OpenCode, Antigravity and Claude (`4` does nothing while Antigravity is off, as it is by default), `6` History, `7` Library, `8` Settings. The best-effort agents Cursor, Copilot, Pi, Kilo and Grok follow under a **Best effort** label once enabled and have no digit (open them from the sidebar or with `:cursor`, `:copilot`, `:pi`, `:kilo`, `:grok`); `Mod+,` and `:settings` open Settings. `?` lists every key, command and state; `:` or `Mod+k` opens the command line. Tab moves through the sidebar, the top bar and then the page, with a visible focus ring.

The top bar has **Check** (reads the installed state again, writes nothing) and **Update all** (reviews everything that can be updated). Every state is said in words: **Up to date**, **Update ready**, **Needs your decision**, **Yours**, **Fix by hand**, **Not managed**.

- Overview - a one-sentence headline and a count of the six states, a card per enabled agent (its rules, agents, skills and settings or MCP rows; a click opens the agent's page), security findings that are worth a look (advice only), the last update with its receipt, and a collapsed **Workspace folder** cell: the folder and its facts, **Open folder** and **Backups folder**, uninstall with preview, session-scoped **Recover previous uninstall**.
- Codex, OpenCode, Cursor, Claude, and the light tier (Copilot, Pi, Kilo, Antigravity, Grok; rules, skills and MCP rows, runtime health) - one cell per surface with its state and a switch, **Let Riggverk manage this** (autosaved), a **Best effort** line under the name of a best-effort agent, runtime health, safety notes, install review. Anything that needs your decision is a card with buttons: **Compare** folds a read-only diff out in the page, then keep yours, merge in the updates, use Riggverk's version or use Riggverk's defaults, each through a preview first. OpenCode health also asks the installed CLI (version, whether the default agent resolves, whether the configured models are listed; bounded, parse-only, never logged), and the page adds a Model cell with the override (`model`, `small model` and an optional `subagent model` for the read-only subagents; each row shows its source and whether it is applied, and `x` resets it to the bundled default).
- Library - the material the app ships and your own, in the manner of System Settings: a search field, the topics Rules, Skills, Agents, Docs, Configs and Packs as tabs, and each topic as grouped rows with their verbs (Read, Edit, Edit refinements, Forget pack; under Rules, Use on a Code comments, Answer style or Decisions level). Opening a row drops a sheet over the page: the rendered text of a bundled item, or an editor for the text that is yours (a personal doc in `docs/context/`, made with New doc, and under Rules the refinements below the managed block of each enabled harness's rules file, with the effective file and the diff against disk beside them). Bundled items are read from the app's bundle, are read-only, and change with an app update. Unsaved edits are guarded: Discard, Keep editing or Save and continue. Keys: `/` or `Mod+F` search, `[` and `]` topic, arrows between rows, `Mod+S` save, `Esc` close, `Mod+N` new doc.
- History - every update, newest first, each with what it changed, what it checked, what it left for you and its backup; **Undo this update…** on the newest completed one (a dry run and a confirm first).
- Settings - appearance (theme, text size, motion, colors), one switch per agent (best-effort agents tagged), the workspace folder, and the landing page (Overview or Library).

Full uninstall removes proven app-owned files, preserves modified and unknown files, leaves merge-managed configs and rules files in place, and records a rollback-capable transaction. **Recover previous uninstall** exists only for the current app session.

### Settings

Stored in `settings.json` under the app support dir; autosaved.

| Setting | Default | Description |
| --- | --- | --- |
| `enabled_harness_ids` | `["codex", "opencode", "claude", "cursor"]` | Positive allowlist for visible and writable harnesses; `"copilot"`, `"pi"`, `"kilo"`, `"antigravity"` and `"grok"` can be added and are off by default (also for older files that name the four or lack the field). Disabling hides the harness UI and blocks new managed writes without deleting files or target preferences. |
| `enabled_target_ids` | `["codex_rules", "opencode_rules", "claude_rules", "opencode_agents", "claude_agents", "codex_agents", "opencode_config", "cursor_setup", "copilot_rules", "copilot_mcp", "pi_rules", "pi_mcp", "kilo_rules", "antigravity_rules"]` | Targets Install is allowed to write. Turn them on or off with the switch on an agent page. A target that is off is skipped by preview, apply, and status. |
| `workspace_path` | unset (`~/.config/riggverk`) | Custom workspace folder saved by an earlier version; Settings no longer picks one. It stays in use while it holds the app's state folder (`.riggverk/managed-state.json`, or the state of an earlier release), also after the old copies are removed. `R` in Settings (or `:workspace reset`) asks first, then clears it and returns to the default folder; the old folder and its ownership records are left as they are and the app cannot switch back to it. Generator scripts the app runs always come from the bundled read-only copy, not from this folder. |
| `appearance` | `"dark"` | `"dark"`, `"light"`, or `"system"`. |
| `app_font_size` | `"medium"` | `"small"`, `"medium"`, `"large"`, `"extra-large"`. |
| `motion` | `"full"` | `"full"`, `"subtle"`, or `"off"`. `"off"` stops animations and transitions; the OS reduced-motion preference always counts as `"off"`. Older files with `reduce_motion: true` load as `"off"`; the legacy `reduce_motion` flag is still written beside it. |
| `landing_view` | `"start"` | View shown on start: `"start"`, `"library"`. |
| `last_seen_version` | unset | App version whose "what's new" was handled. Set by the app, not in Settings: it records the version on a fresh install and after the overlay is closed on the first launch after an update. `:whatsnew` opens the notes at any time. |
| `update_check` | `"ask"` | When the app looks for a new version: `"ask"` (nothing is requested until you choose), `"daily"` (once a day at startup) or `"manual"` (only from Check for Updates). |
| `last_update_check` | unset | When the last successful update check finished, in seconds since the Unix epoch. Set by the app, not in Settings. |

Target toggles gate these surfaces: rules, agents, and config per harness (`claude_config` is the attribution setting above, `claude_skill_overrides` the skill overrides of the same file), Cursor agents plus MCP (`cursor_setup`), the rules file (`copilot_rules`, `pi_rules`, `kilo_rules`, `antigravity_rules`) and the Playwright MCP entry (`copilot_mcp`, `pi_mcp`, `kilo_mcp`, `antigravity_mcp`, `grok_mcp`) of each light harness; they only act once their harness is enabled. Six targets are off by default: `codex_config` because it rewrites the Codex approval and sandbox posture, `claude_config` because it changes how Claude Code attributes commits and pull requests in your `~/.claude/settings.json`, `claude_skill_overrides` because it changes how Claude Code lists skills in the same file, `kilo_mcp` because Kilo's main config file may hold provider keys, `antigravity_mcp`, opt-in the same way, and `grok_mcp` because `~/.grok/config.toml` may hold an `api_key`. Settings files from before target gating are migrated once: every default stays on, and any target you had enabled or whose surface is already managed stays on, so nothing already installed is dropped. Later additions to the defaults (the light rules targets, then `copilot_mcp` and `pi_mcp`, then `antigravity_rules`) are added to older files without touching a toggle you switched off. Skills and the `workspace` row are never gated.

Harness enablement is an explicit preference, not tool detection. Re-enabling restores UI, health checks, and target selections but does not install. Full uninstall still covers proven app-owned files of disabled harnesses.

### Environment variables

| Variable | Scope | Effect |
| --- | --- | --- |
| `RIGGVERK_WORKSPACE_PATH` | app, dev/test | Overrides the workspace path. Takes precedence over Settings. |
| `RIGGVERK_BACKUP_DIR` | app | Overrides the backup root. Must not be `/`, the home directory, or a drive root. |
| `CODEX_HOME` | app | Codex home for config, rules, and agents (default `~/.codex`); a customized home also holds Codex's skills. |
| `CODEX_SKILLS_PATH`, `CLAUDE_SKILLS_PATH`, `OPENCODE_SKILLS_PATH`, `CURSOR_SKILLS_PATH`, `CURSOR_AGENTS_PATH`, `CURSOR_MCP_CONFIG_PATH` | app | Skill, agent, and MCP path overrides for isolation and tests. `CLAUDE_SKILLS_PATH` must lie inside the home folder; `OPENCODE_SKILLS_PATH` and `CURSOR_SKILLS_PATH` only locate the older copies that are cleaned up. |
| `PLAYWRIGHT_MCP_CONFIG_PATH`, `PLAYWRIGHT_BROWSERS_PATH` | app | Where a Playwright MCP config file of 2026.12.1 or earlier is looked for, and the browser cache. Do not set `PLAYWRIGHT_BROWSERS_PATH=0`. |
| `XDG_CONFIG_HOME` | app (Linux) | Moves the app support and backup dirs. |

Overrides are honored in release builds too. Use them with a temporary `HOME` when testing.

## Security model

- Frontend actions invoke named backend commands only; no frontend-supplied shell strings, no `sh -c`, no Tauri shell plugin.
- Install destinations are allowlisted and path-contained; managed paths reject symlinks.
- Existing files that Install or a Library save (a personal doc, or the refinements in a rules file) would overwrite are backed up first, owner-only (0700 dirs, 0600 files on Unix).
- Config and rules merges preserve user-owned content or refuse unsafe writes with zero mutation.
- Credential-bearing files and unrelated personal files are outside the workspace contract.
- Python generators and merge scripts run from the bundled copy, never from the workspace.
- Library → Packs → Import skills… accepts a local folder or a public GitHub URL. Preview from GitHub uses anonymous HTTPS to api.github.com, pins the commit and checks each file before import. Confirm the owner and revision yourself. Select remote skills explicitly, then review the separate Update plan. No cloning, login or execution of downloaded scripts.
- Built-in file blocks can be extended with a signed, local list under Library → Packs → Signed skill definitions. This is a skill installation check, not a general malware scan. See [Skill security](docs/SECURITY_MODEL.md#local-skill-security).
- For app updates the check runs only after you turned on "Check daily" or chose Check for Updates, and a download starts only after you reviewed the new version and pressed Download and restart. Updates must carry the release key's signature. The agents' own tools, such as the Playwright MCP entry that runs `npx`, use the network on their own terms.
- Each harness page has a read-only `security` group: it reads named permission and sandbox keys of that harness's global config in memory, shows no values, and never reports a setup as secure. What Riggverk enforces per harness and what stays up to you is in the bundled Security Baseline (Library, Docs; `resources/default-workspace/docs/SECURITY_BASELINE.md`).

See `docs/SECURITY_MODEL.md` for the full boundaries.

## Verification

The local release check is the gate: run `./scripts/release-check.sh` before merging and before a release. GitHub Actions runs on pull requests and pushes to main: the repository checks and the Rust tests in four cargo-nextest partitions on Linux, the Windows checks (`windows-checks.yml`), and on pushes to main the whole gate on macOS. CI does not build or sign releases. The Bash release check is macOS and Linux only (see `docs/RELEASE.md`).

```bash
python3 scripts/generate.py check
python3 scripts/check-skill-routing.py
python3 scripts/check-retired-workspace-files.py
python3 scripts/check-readme-docs-drift.py
npm run typecheck
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo check --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
./scripts/release-check.sh
```

`release-check.sh` runs the apply smokes in temporary `HOME` directories; it never touches the real home. UI, dialogs, filesystem actions, and native harness setup still need the manual Tauri smoke in `docs/APP_RELEASE_SMOKE.md`.

## Credits

Several bundled skills adapt methods from open skill collections. The wording is Riggverk's; the ideas are theirs. [NOTICE.md](./NOTICE.md) has the exact sources, commits and licenses, and each adapted skill names its upstream in `metadata.source`.

| Source | Used in | License |
|---|---|---|
| [Matt Pocock's skills](https://github.com/mattpocock/skills) | `diagnose`, `tdd`, `prototype`, `handoff`, `context-budget`, `retro`, `grill-me`; the idea behind `zoom-out` | MIT |
| [obra/superpowers](https://github.com/obra/superpowers) | `implementation-plan`, `delegate`, `review-response` | MIT |
| [raddue/crucible](https://github.com/raddue/crucible) | the fresh-critic loop in the adversarial skills | MIT |
| [dementev-dev/adversarial-review](https://github.com/dementev-dev/adversarial-review) | the read-only critic and its adjudication | Apache-2.0 |
| [tornikeo/declaude](https://github.com/tornikeo/declaude) and [shade-familiar/sabotage-finder](https://github.com/shade-familiar/sabotage-finder) | the idea behind `agent-integrity-audit` | MIT |
| [openai/skills](https://github.com/openai/skills) | `ci-triage`, `review-response` | Apache-2.0 |
| [t3dotgg/tstack](https://github.com/t3dotgg/tstack) | `pr-workflow`, `review-response`, `pr-modernize` | MIT |
| [cloudflare/security-audit-skill](https://github.com/cloudflare/security-audit-skill) | `security-audit` (vendored) | MIT |
| [anthropics/skills](https://github.com/anthropics/skills) | the framing behind `frontend-design` | Apache-2.0 |
| [emilkowalski/skills](https://github.com/emilkowalski/skills) | the motion guidance in `frontend-design` | MIT |
| [pbakaus/impeccable](https://github.com/pbakaus/impeccable) | the design checks in `frontend-design` | Apache-2.0 |
| [Lobe Icons](https://github.com/lobehub/lobe-icons) | the agent icons; the marks belong to their owners, and Riggverk is not affiliated with or endorsed by them | MIT |

See [NOTICE.md](./NOTICE.md) for third-party license information.
