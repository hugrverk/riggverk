# App Release Smoke

The user journeys a release must not break are in `docs/journeys/riggverk.md`. Walk them with the `journey-qa` skill, which keeps a screenshot for every step; this file stays the full manual checklist.

Manual smoke checklist for Riggverk builds. It complements `scripts/release-check.sh`, which covers syntax, bundled-default checks, source scans, the app build, Cargo checks, apply smokes in temporary `HOME` directories, and the backend runtime smoke. It does not drive the webview or an installed bundle.

Run this in the real Tauri app (not Vite only: `invoke` does not exist there) with isolated paths:

```bash
export HOME="$(mktemp -d)"
export RIGGVERK_WORKSPACE_PATH="$HOME/workspace"
export RIGGVERK_BACKUP_DIR="$HOME/backups"
npm run tauri dev        # or open the built bundle from this shell
```

The digit keys below are fixed: `1` Overview, `2`-`5` the primary agents Codex, OpenCode, Antigravity, Claude, `6` History, `7` Library, `8` Settings. Copilot, Pi, Kilo, Antigravity and Grok are off by default (`4` does nothing until Antigravity is on). The best-effort agents Cursor, Copilot, Pi, Kilo and Grok sit under a **Best effort** label after the primary ones and have no digit (they open from the sidebar or with `:cursor`, `:copilot`, `:pi`, `:kilo`, `:grok`); each of their pages shows a **Best effort** line under its name, and Settings tags their switches. The page names (Overview, agent pages, History, Library, Settings) are the sidebar's.

## Project health in a disposable profile

- [ ] Create a test folder outside the app data folder. Write `Use tabs.` to AGENTS.md and `Never use tabs.` to CLAUDE.md. Add a copy of one installed skill in .agents/skills. Drop the folder onto Project health. The path fills without starting a scan.
- [ ] Inspect the folder. Check both file references, the overlapping name, global paths and the focused agent. Verify keyboard activation at minimum size. Clear and inspect an empty folder. No prior results should remain.
- [ ] Add `apps/web/AGENTS.override.md` with `Never use tabs.` and a sibling `AGENTS.md`. Enter `apps/web` as the working folder. Check the Codex hierarchy, skipped sibling and both line references. Enter `../other` and confirm that the view refuses it and clears the old scan.
- [ ] Inspect a linked folder and an oversized rule file. Expect a refusal or a partial check. Leave the view and return. Confirm the path is empty and no project file changed.

## Pack selection on a fresh and an existing profile

- [ ] Start with a new isolated home and no workspace override. Compare names and counts with `src/lib/skillPackages.json`. Standard selects all groups without the optional flag. Opening the app leaves the data folder absent.
- [ ] Choose Base only. Verify the exact Base set. Enable Frontend and Delivery separately and check the union after each step. Standard restores the initial set. All bundled selects the full catalog. Exclude personal replacements from these counts.
- [ ] Open Packs from Overview. Turn on Adversarial, verify a pending change for each member, inspect a shared destination, then discard. Filter the pack by name and repeat using the visible matches.
- [ ] Select an agent and expand Context health. Try an invalid budget, then one character below the estimate. Change presets and check the delta against the saved selection. Toggle a group and return to the same agent. Its test budget stays separate from other agents and causes no pending update by itself.
- [ ] At the minimum window size, scroll down in Packs and switch to Rules. The first rules file should be visible. Open it, expand Rules health and resize the window. The sheet title and Close button must remain visible as the body scrolls.
- [ ] In Library → Rules, open editable refinements in the test home. Enter `Run tests.` twice and add `Never run tests.` below the fold. Open Rules health. Check a duplicate and a possible contradiction. Jump to the last match by mouse with the textarea focused and again by keyboard. Verify the selected line is visible in the editor, the draft is unchanged and Discard leaves the file alone.
- [ ] In Claude Client evidence, paste a Skills table with the same known name under User and MCP. Check for both sources and a collision. Paste an unknown name alone and confirm zero matches without echoing the name.
- [ ] With a complete Codex scan and no pending draft, expand Client evidence. Paste only two selected names, one per line. Expect two matches and zero global matches. Paste the heading `### Available skills` and the row `- diagnose: (file: r0/diagnose/SKILL.md)`. Expect one match if selected and an unknown source for this abbreviated path. No pasted path should remain visible. Check that Clear comparison, switching agents and refreshing remove the result.
- [ ] Save and preview a mixed selection. Cancel file review. The choices persist across restart and no agent files changed. Apply after reviewing again. The receipt and History agree on file counts.
- [ ] Repeat with old settings, a personal override and disabled names. The upgrade keeps those choices. Switching presets leaves personal skills intact. A stale selection must refuse to save.
- [ ] Apply Base only over Standard and undo the update. Verify that the original files return, Overview still names Base only as the saved selection and Review packs opens the Base group. Select Standard again and verify the review has no changes.
- [ ] For older full-catalog journeys and the tdd editing checks below, select All on Overview before installing.

## 1. Preflight

- [ ] `git status --short` is clean; commit and branch noted for the report
- [ ] `./scripts/release-check.sh` passes
- [ ] `npm run tauri build` succeeds (skip if the environment cannot build bundles)
- [ ] No secrets, private keys, names, or credential-bearing data in `resources/default-workspace/`
- [ ] `./scripts/release-size-report.sh` sizes are in the expected range

### Optional OpenCode check after a CLI change

Use a wrapper that runs OpenCode in a throwaway home with isolated config and data directories. Set `RIGGVERK_LIVE_OPENCODE` to the wrapper path and `RIGGVERK_LIVE_AGENT` to an agent that setup provides. Run `cargo test --manifest-path src-tauri/Cargo.toml --locked live_default_agent_probe -- --ignored`. Confirm one test passes. It checks version detection, a known agent and a missing agent without a model call. Record a skip if the CLI is unavailable.

## 2. Launch and shell

- [ ] First launch on a fresh profile: the Overview says `Nothing is set up yet.`, the Workspace folder cell reads Up to date (nothing to remove), no generic error line, no path chooser anywhere
- [ ] Expanding the Workspace folder cell shows `~/.config/riggverk` (or the isolated override)
- [ ] Fresh profile: launching creates no `~/.config/riggverk`; agents are not gated; `u` on an agent page installs it without the workspace and creates the folder owner-only (0700) holding only `.riggverk/`
- [ ] The sidebar lists Overview, the enabled agents, History, Library and Settings in that order; the Mac traffic lights sit clear of the brand row; the top bar and the sidebar drag the window; Check and Update all sit in the top bar
- [ ] Type `?` using the active layout (Shift and the key marked + on a Swedish Mac). Holding the key keeps help open. Release and press it again to close. In a text field the character stays in the field.
- [ ] Click the top bar's `?` button. Escape closes Keyboard shortcuts and returns focus to the button.
- [ ] `:` opens the command line; `:help`, `:codex`, `:theme toggle`, an unknown command (error, no crash)
- [ ] `:whatsnew` opens the release notes (Escape closes); the first launch after an update shows them once, a fresh install does not
- [ ] `Mod+k` opens the command line, `Mod+,` opens Settings, also from inside a text field
- [ ] `1`-`8` open their fixed pages (the digit of a turned-off agent does nothing); `h` and `l` do nothing; `/` focuses the Library search; Escape leaves a text field
- [ ] Digits and letters typed into a text field are not treated as shortcuts; Escape leaves the field
- [ ] Tab goes sidebar, top bar, page, and the focus ring is visible on every stop; the actions of each page are visible buttons that show their key; there is no status bar
- [ ] An error line is dismissed with Escape

## 2b. The screens

Run these on a profile with a few things to decide (edit `~/.claude/CLAUDE.md` inside its block, edit `~/.claude/skills/tdd/SKILL.md`, change `approvals_reviewer` in `~/.codex/config.toml` with `codex_config` on) and once on a fresh one.

- [ ] **Setup health**: expand the row in Overview. Check that an extra personal skill appears outside the saved selection, and a disabled file still on disk is counted separately. Select an agent to open its Skill health details. Repeat during a refresh and with an unreadable folder. Neither should report missing files from an incomplete scan.
- [ ] **Overview**: the headline matches the counts under it (`Your setup works.`, `Nothing is set up yet.`, `Everything is set up.`); the summary row names the six states in words and omits a state with none; a flow map with the sources (Riggverk base, your refinements, one node per pack) on the left and one node per agent on the right (a ring in its state's hue, the filled square for a decision, dimmed when off); selecting an agent, a source or a curve fills the inspector beside it (rows, receipt, actions; Open an agent opens its page) and Esc clears it; the inspector's home view holds any decision, Review installation on a fresh profile and the last update with Undo and History; a run is followed in the inspector and on the map; **Worth a look** lists risky findings and says they are advice only; the line for agents that are off leads to Settings; the Workspace folder cell opens and closes with the keyboard
- [ ] **Check** reads again and says when (`checked HH:MM` in the sidebar foot) without writing; **Update all** opens the review of everything and is disabled with its reason when everything is current; `p` previews with no apply path
- [ ] **Agent page, decisions**: the rules card, the files card and (Codex) the config card come first and span the width; each says what happened in words and has its buttons with their keys; a part that is off reads **Not managed**; the switch "Manage with Riggverk" autosaves
- [ ] **Compare**: the button toggles `aria-expanded`; the diff folds out under the card (side by side), writes nothing and asks for no token; Escape or `d` folds it away; under motion `subtle` and `off` it appears at once
- [ ] **Merge in updates…**, **Use Riggverk's version…** and **Use Riggverk defaults** each open a review first (the exact file, the files and backup name, or the exact keys); Enter does nothing, `y` or the Apply button applies, `n` cancels; the card becomes **Up to date** afterwards. **Keep mine** and **Hand back** ask first
- [ ] **Use Riggverk defaults** (Codex, `approvals_reviewer` differing): the review lists the key with Riggverk's value and yours, nothing else; after `y` only that key in `config.toml` changed, the file has a backup, comments and other keys are untouched, and `z` restores the previous bytes; a preview made before an edit of `config.toml` is refused as stale
- [ ] **History**: every update newest first with a pill (**Done**, **Undone**, **Failed**) in words; a row opens to its receipt (Changed, Checked, Left for you, Backup) and the newest is open; the list is the same after a restart; **Undo this update…** is offered on the newest completed update only, asks first (dry run, confirm), and the row then reads **Undone**; an empty profile says nothing has been updated yet
- [ ] **Library packs**: a pack in `packs/<pack>/skills/` appears under Skills (Yours) as `pack:<name>` and under Packs, read-only, with its state ring; **Forget pack** asks first; a skill shadowed by a bundled one says "shadowed · bundle wins" and offers **Use mine…** (asks first; the row then reads "used in place of the bundled skill" with **Use bundled**, the bundled row reads *Replaced* with **Use bundled** too, and the next Update shows one update per installed copy; after the pack folder is removed without an Update in between, the bundled row offers **Clear choice**); an empty Packs topic says **No packs** with the packs folder
- [ ] **Pack routing**: a pack with a valid `routing.md` shows a `routing.md` row with its lines under Packs, and the next Update lists every rules file as an update whose diff adds them under `## Pack skill routing`; Undo puts the previous block back; a line naming a bundled skill shows `routing.md is not used: line N ...` under the pack problems and nothing is added
- [ ] **Public GitHub preview** — In a temporary profile, preview a public skill folder. Confirm the pinned owner, repository and full commit. It starts unchecked. Confirm a URL with a query is refused. Re-import asks before contacting GitHub again.
- [ ] **Signed list** — In a test build with a disposable signing key, preview a signed revision and cancel. Confirm no change. Apply the same file and check that a matching skill is refused. Check rejection of tampering and replay, then verify that uninstall is still possible.
- [ ] **Skill security** — In a temporary profile, open Library → Packs → Check installed skills. Give two copies the same SKILL.md and different supporting files. Confirm both copies show a difference. Confirm the scan leaves both folders unchanged.
- [ ] **Import review** — Drop a collection containing a plain new skill, a scripted skill and a refused skill. Only the plain one starts selected. Check the scripted skill by keyboard. Confirm changing the path clears the selection and Escape returns focus to the opener.
- [ ] **Imported routing**: import a skill with a routing suggestion, verify it starts unchecked, opt in, then edit it with **Routing…**; confirm the line appears in the imported pack and the next Update preview
- [ ] **Settings**: Theme, Text size and Motion are segmented controls that autosave; colors take a hex with a contrast warning; each agent has a named switch; the landing page is Overview or Library; `R` asks before it resets the workspace folder
- [ ] Both themes and the window at its minimum size: nothing overflows sideways at the largest text size, text stays readable, state words are never color alone

## 3. Install review

- [ ] Fresh state: the Overview says `Nothing is set up yet.`; **Update all** opens a plan with create rows for every enabled agent and a backup/rollback footer; `u` on an agent page does the same for that agent
- [ ] `n` (and Escape) cancels; nothing was written (check the isolated workspace dir)
- [ ] `p` shows the plan with no apply path; `n` closes it
- [ ] `u` then `y` on a harness installs it: `.riggverk/managed-state.json` exists; no `.riggverk/workspace.json` is created and no bundle file (`docs/`, `skills/`, `templates/`, ...) appears in the data folder
- [ ] The run line under the page (on every page, Library, History and Settings included) shows the progress while it runs, then **Done** with the time, **Undo last update…**, **Details** (the redacted log, with a Copy output button) and **Dismiss**; a second `u` reports `nothing to change`, no mutation
- [ ] `d` expands a row's details; `c` jumps to the next conflict; `j`/`k` move rows
- [ ] A modified installed harness file (for example `~/.claude/skills/tdd/SKILL.md`) appears as a conflict row (`preserved, skipped`), `y` applies only the safe rows, and the conflict file is unchanged
- [ ] Moving the conflicting file away and installing again updates it
- [ ] A stale plan (change the installed file between preview and `y`) fails with a re-preview prompt; `r` previews again
- [ ] `:update codex`, `:update --all`, `:preview opencode` open the same review; `:update` without a target explains itself
- [ ] Each page has exactly one install path (`u`); no per-surface mutation or duplicate skills install controls exist
- [ ] Overview: `o` and **Open folder** open the workspace folder; `B` and **Backups folder** open the backups folder; `r` and **Check** refresh

## 4. Target toggles

- [ ] Codex page: the switches turn targets on and off (Space or Enter on a focused switch), the change autosaves (no Save button)
- [ ] Fresh settings: every target is on except `codex_config`, `claude_config`, `kilo_mcp`, `antigravity_mcp` and `grok_mcp`
- [ ] With `codex_config` off, a Codex plan has no config rows and `~/.codex/config.toml` is untouched
- [ ] With `claude_config` off, the Claude page shows `config` as off ("Claude Code keeps its default commit and PR attribution") and `~/.claude/settings.json` is not opened or changed
- [ ] Turning a target off hides its surface from the plan and the status shows it as `off`
- [ ] Turning it on adds it back to the next preview
- [ ] Legacy settings file without `target_defaults_version`: migration keeps targets that were enabled or already managed
- [ ] The skills surface and the workspace folder are never gated

## 5. Rules block, Merge in updates, Keep mine

Use fixture files in the isolated `HOME` (`~/.claude/CLAUDE.md`, `~/.codex/AGENTS.md`, `~/.config/opencode/AGENTS.md`).

- [ ] Absent rules file: install creates a file holding the `BEGIN`/`END RIGGVERK BASE` block
- [ ] Text added below the END marker survives an update; a base update reports `update_available` and how many refinement lines it keeps
- [ ] Edited block: conflict `base_block_edited`, file unchanged by `y`
- [ ] Pre-existing file without markers: conflict `legacy_diverged`; file identical to a shipped base is wrapped after a full backup
- [ ] Agent page rules card: **Compare** (`d`) folds out the diff, **Merge in updates…** (`v`) shows the conversion preview (exact resulting file) and applies only on `y`, **Keep mine** (`m`) asks first and leaves the file as is; `:rules` mirrors them
- [ ] Convert keeps changed `##` sections below the END marker and writes a backup under `setup/`
- [ ] Keep mine changes the state to Yours ("base updates available, you manage this file") and writes `.riggverk/rules-preferences.json`; install no longer touches the file
- [ ] Malformed markers (duplicate, unpaired, reordered) refuse with zero mutation
- [ ] Non-empty `AGENTS.override.md` next to Codex rules produces a Codex health warning

## 5b. Skill and agent conflicts (Compare, Keep mine, Hand back, Use Riggverk's version)

Use the isolated `HOME`; install the skills and agents first, then edit `~/.claude/skills/tdd/SKILL.md` and `~/.claude/agents/verifier.md`.

- [ ] The edited files are decisions ("edited since Riggverk wrote it"); the Claude page shows `tdd` and `verifier` on the skills and agents cards with their folder and the agents that read it, and the cards say how many files you edited
- [ ] **Compare** on `tdd` folds out the diff (yours against bundled, read-only, nothing written); **Next file** (`c`) moves between files; Escape folds it away
- [ ] A file that differs only in line endings says so; a binary file and a file with a private-key block show no text
- [ ] **Keep mine** (`m`) asks first; after confirming, the file reads "you manage", the card no longer counts it as a decision, `u` leaves the file untouched and `.riggverk/kept-files.json` names it; no backup is made
- [ ] After the bundled file changes (a new release), the unit says "bundled update available"; the file is still not written
- [ ] **Hand back** on a kept file hands it back at once and the file is a decision again
- [ ] A skill directory that is a symlink, or a directory where a file belongs, is a conflict with no Compare or Keep mine
- [ ] Codex config on, one enforced key changed by hand (`approvals_reviewer = "auto_review"`): the card shows the key with Riggverk's value and yours; **Keep mine** (`m`) asks first, then the cell reads "you keep 1", `config.toml` is untouched, `.riggverk/config-preferences.json` names the key, and **Hand back** returns it
- [ ] A retired skill (not bundled) that you edited and kept survives `u` with all its files; uninstall leaves kept files and `kept-files.json`
- [ ] Take bundled: edit `~/.claude/skills/tdd/SKILL.md` (and one more file of another skill, which you leave alone), choose **Use Riggverk's version…** (`b`) on `tdd`. The review writes nothing and shows the files, the backup name (`artifacts/skill-claude-tdd~SKILL.md`), the diff and "your files are backed up first"; Enter does nothing; `n` cancels. After `y` the file equals the bundled one, the unit is gone from the list, the other conflict is untouched, other pending updates were not applied, and the choice to keep it (if it was kept) is gone
- [ ] The backup of that transaction (backup folder, `setup/<run>/artifacts/skill-claude-tdd~SKILL.md`) holds your exact bytes; `z` restores them and the unit is a conflict again (not kept); if you edit the file again after take bundled, `z` leaves your edit and says so
- [ ] Use Riggverk's version is disabled with its reason on a retired skill and while another task runs; after keeping or handing back with a review open, `y` is refused as stale and `r` previews again
- [ ] Copy the bundled file over a kept file by hand, then run any Install: the choice for that file is gone (its next edit is a conflict, not silently kept)
- [ ] The Overview inspector lists the agent's decision and opens its page; `:resolve diff tdd` does what Compare does and `:resolve bundled tdd` opens the same review as **Use Riggverk's version…**

## 6. Rollback and uninstall

- [ ] After `y`, the run line shows **Undo last update…** and takes focus; `z` or the button (or `:rollback`) runs a dry run and a confirm, then restores the backed-up files; the History row then reads **Undone**
- [ ] `:rollback` with nothing to roll back says so
- [ ] Backups exist under `setup/<transaction id>/` with `manifest.json`, `artifacts/`, `managed-state.previous.json` (dirs 0700, files 0600); Library saves of personal docs under `docs/custom_<slug>-<timestamp>/`, of rules refinements under `docs/rules-<surface>-<timestamp>/`
- [ ] The Workspace folder cell lists the backup run count and the root path; **Backups folder** (`B`) opens the folder
- [ ] **preview uninstall** classifies removable, preserved, and merge-managed artifacts; modified and unknown fixture files stay on disk after uninstall
- [ ] Merge-managed rules files with user text outside the block are kept; a file with only an unedited block is removable
- [ ] **uninstall everything** removes proven app-owned files (old workspace copies the app still owns included); the data folder, its `.riggverk/` state, `docs/context/` and your own files stay
- [ ] **Recover previous uninstall** stays visible after the uninstall
- [ ] **preview recovery** is read-only and reports restore, already restored, and conflict counts
- [ ] **restore workspace** opens a confirmation; Escape closes it and focus returns to the button; cancel leaves the candidate unchanged; **confirm restore** brings workspace and harness state back and the card disappears
- [ ] A changed or occupied restore target reports a conflict and restore stays disabled
- [ ] No console errors during install, rollback, uninstall, and recovery

## 6b. Cleanup of old workspace copies

Run with a temporary `HOME` (never the real one), with `RIGGVERK_WORKSPACE_PATH` unset so the default folder is used (this seed puts the earlier release's folder in place; the first apply moves it to `$HOME/.config/riggverk`). The tag `v0.1.0-rc.1` must exist locally. Seed the data folder with what an earlier release installed, from the repository root:

```bash
export HOME="$(mktemp -d)"
unset RIGGVERK_WORKSPACE_PATH
export RIGGVERK_BACKUP_DIR="$HOME/backups"
mkdir -p "$HOME/seed" "$HOME/.config"
git archive v0.1.0-rc.1 resources/default-workspace | tar -x -C "$HOME/seed"
mv "$HOME/seed/resources/default-workspace" "$HOME/.config/agent-workspace"  # residue-allow: seeds the earlier release folder
cd "$HOME/.config/agent-workspace"  # residue-allow: seeds the earlier release folder
echo "my notes" > notes.txt                          # your own file
mkdir -p docs/context && echo "mine" > docs/context/mine.md   # a personal doc
echo "edited" >> README.md                           # an edited copy
find . -type f -print0 | sort -z | xargs -0 shasum > "$HOME/before.sha"
cd - >/dev/null
npm run tauri dev
```

- [ ] Launch changes nothing: the Workspace folder cell reads `N old copies to remove`, and the files in the data folder are unchanged (rerun the `find` above, with `-not -path './.riggverk/*'`, into `$HOME/launch.sha` and `diff` it against `before.sha`)
- [ ] **Update all** (or `:update workspace`) opens a review that lists the removals per top-level folder (for example `- skills/ (N old copies; backed up, z restores them)`) and `README.md` as left in place ("edited or not the app's: left in place"), with no conflict rows; `n` cancels and nothing changes
- [ ] `u` then `y`: the data folder holds only `.riggverk/`, `docs/context/mine.md`, `notes.txt` and the edited `README.md`; emptied folders are gone; `.riggverk/` and `docs/context/` are untouched; the Workspace folder cell shows `personal docs 1`, `ownership records present` and `left in place 1`
- [ ] `z` (dry run, then confirm): every file is back byte for byte (rerun the `find` with `-not -path './.riggverk/*'` into `$HOME/after.sha`; it equals `before.sha`) and the previous ownership records are restored; the cell reads `N old copies to remove` again
- [ ] `u` then `y` again: the cell reads Up to date and `u` is off (`already current`); `p` previews nothing to apply, and the edited `README.md` is still listed as left in place
- [ ] A symlink in place of a copy, and a copy below a symlinked folder, are listed as left in place and untouched; a folder where a copy was is left in place too
- [ ] **uninstall everything** on a freshly seeded profile removes the old copies the app still owns and keeps the data folder, `.riggverk/`, `docs/context/`, `notes.txt`; **Recover previous uninstall** is reachable
- [ ] A seeded folder saved as the custom folder (Settings state from an earlier version) stays configured after the cleanup

## 7. Codex 0.134+ migration

- [ ] `approval_policy`, `approvals_reviewer`, `sandbox_mode`, and `apps._default.*` apply correctly with `codex_config` on
- [ ] `model` and `model_reasoning_effort` are never seeded; an existing value is never changed or reported as drift
- [ ] App-shaped legacy `profile = "safe"` / `"workspace-write"` selectors and `[profiles.*]` tables are removed while still app-shipped
- [ ] Custom profiles, unrelated keys, MCP entries, personality, comments, and same-line inline comments remain
- [ ] Ambiguous managed lines refuse safely with zero mutation
- [ ] With `CODEX_HOME` set, rules, agents, config, and skills land under it (nothing for Codex in `~/.agents/skills`)
- [ ] With the default `CODEX_HOME`, skills land in `~/.agents/skills`; the app's older copies in `~/.codex/skills` are removed by one reviewed update (`.system` stays), and an edited copy stays and is reported
- [ ] Disabling a harness in Settings changes the next preview only; the update removes the app's copies from a folder no enabled harness reads

## 7b. Claude attribution (`claude_config`)

Use a scratch profile or back up `~/.claude/settings.json` first.

- [ ] Claude page, the `config` cell is off (**Not managed**); its switch turns it on, and the review of a missing file says `+ ~/.claude/settings.json (new file)`, `~ settings.json attribution.commit (added)` and `~ settings.json attribution.pr (added)`
- [ ] Install writes `attribution.commit` and `attribution.pr` as `""`; a commit made by Claude Code in a scratch repo has no `Co-Authored-By` trailer, and a PR it opens has no "Generated with Claude Code" line
- [ ] A file with `env`, `hooks` and `permissions` keeps all of them, in order, after Install; the row then reads current ("attribution hidden by Riggverk ...")
- [ ] `z` after the Install restores the file as it was (or removes it, if the Install created it)
- [ ] Custom `attribution.commit` text, `"attribution": false`, `includeCoAuthoredBy`, or both keys `""` that Riggverk did not write: the row says "you set attribution yourself" and the file is not changed
- [ ] A comment, a trailing comma or an unexpected `attribution` type is a conflict with a fixed reason and no file text; nothing is written
- [ ] With `CLAUDE_CONFIG_DIR` set when the app starts, the row is a conflict ("CLAUDE_CONFIG_DIR is set; Riggverk only edits ~/.claude/settings.json") and nothing is written
- [ ] Turning `config` off: the next Update's review says `~ settings.json attribution.commit (removed)` and `~ settings.json attribution.pr (removed)`, and a commit made by Claude Code has its `Co-Authored-By` trailer again
- [ ] Uninstall lists `~/.claude/settings.json` under the files Riggverk's values are taken out of (not as left in place), takes the two values out and does not delete it; Claude health shows nothing from the file
- [ ] Upgrade from 2026.12.1 with the OpenCode config and Cursor installed: the review of the Update lists `~ opencode.json mcp.playwright (updated)`, `~ mcp.json mcpServers.playwright (updated)` and `- ~/.config/playwright-mcp/config.json (removed: no config points to it)`; afterwards neither entry holds `--config`, the file is gone, nothing is pending, and Undo puts the file and both entries back. With the same path pasted into `~/.codex/config.toml` the file stays and nothing is pending for it
- [ ] Uninstall after an OpenCode install over your own `opencode.json` (your own `share`, `permission` and a provider): the preview lists `opencode.json` and `tui.json` under the files Riggverk's values are taken out of, that list is open, and each file has one line per value (`(removed)`, `(restored: your earlier value)`, and for `permission` the line that names OpenCode's own default rules or your earlier rules); afterwards your earlier values and your other keys are in the file, `model`, `small_model` and `$schema` stay, and Undo puts Riggverk's values back

## 8. Settings, workspace folder, harness enablement

- [ ] OpenCode model override, cleared. (a) With no `model` in `opencode.json`: save an override (`model`, `small model`, `subagent model`) and install; clear it (`x`) and open the review: `model`, `small_model` and the role models each read `(now "<id>"; removed)`. After the Update the file holds none of them, and saving another override shows an Update, not a conflict. (b) With your own `model` in the file before the first install: the review reads `model (restored: your earlier value)` and the Update puts your model back in its old place. Undo of either Update puts Riggverk's models back
- [ ] Fresh and legacy settings enable Codex, OpenCode, Claude, and Cursor; GitHub Copilot, Pi, Kilo, Antigravity, and Grok are listed after them and disabled
- [ ] Enable Copilot, Pi, and Kilo: the Copilot, Pi and Kilo items appear in the sidebar under **Best effort**, after Cursor (no digit); each page lists a `rules` row (target toggle on), the `skills` surface and an `mcp` row (toggle on for Copilot and Pi, **off** for Kilo), shows the CLI version (or "not on PATH" with its reason; an nvm-only install shows `· nvm`), the rules row, the `mcp playwright` row and the skills row; Kilo's review notes that `~/.claude/CLAUDE.md` stops being read; Install or Update then writes `~/.agents/skills`, the three rules files (`~/.copilot/copilot-instructions.md`, `~/.pi/agent/AGENTS.md` with owner-only folders, `~/.config/kilo/AGENTS.md`) and the Copilot and Pi MCP entries (`~/.copilot/mcp-config.json`, `~/.pi/agent/mcp.json`, both 0600 when new) and nothing else under `~/.copilot`, `~/.pi`, `~/.config/kilo`; with a Pi `AGENTS.override.md` or an `AGENTS.md`-less `CLAUDE.md` in `~/.pi/agent` the Pi rules row is a conflict and nothing is written; `:p` still previews and `:pi` opens the Pi page
- [ ] MCP entries of the light tier (isolated `HOME`; the CLIs are the maintainer's, the app runs none of these commands). Create: no file, Install writes a file holding only `playwright`. Merge: a file with another server (a fake token in its `env`), an unrelated top-level key and a different key order keeps all of it, with the entry appended; Rollback restores the file byte for byte, or after an edit elsewhere removes only the entry. Conflict: a file with a comment, a trailing comma or a byte order mark, an `mcpServers` that is an array, and a `playwright` entry of your own are each reported with a plain reason, nothing is written and no backup is made; the message shows no text of the file
- [ ] Kilo MCP (`kilo_mcp` off by default): switch the target on; with no config file Install creates `kilo.jsonc`; with a `kilo.jsonc` holding only `$schema` (what Kilo writes on first run) the entry is added and `$schema` stays first; with only a `kilo.json` that one is written and no `kilo.jsonc` appears; with both, `kilo.jsonc` is written. A `~/.kilo/kilo.jsonc` or an `opencode.json` in the config folder makes the Kilo page warn that it wins over the entry. With `XDG_CONFIG_HOME` set to an absolute folder outside `HOME` the files are there and `~/.config/kilo` is untouched
- [ ] Grok (enable it in Settings): the Grok item appears last in the sidebar (no digit); its page lists the `skills` surface and an `mcp` row with its toggle **off**, and no rules cell; the rules runtime row reads `shared` with `~/.claude/CLAUDE.md` while Claude Code and its rules are on, else `none`. Switch `grok_mcp` on: with no `~/.grok/config.toml` Install creates it (0600) holding only `[mcp_servers.playwright]`; with a config holding `api_key`, comments and another server only that table is added, and `diff` against a copy shows no other changed line; Rollback restores the file byte for byte. A config with CRLF line endings or an inline `mcp_servers = { ... }` is a conflict and stays untouched. With `GROK_HOME` set the page warns that `~/.grok/config.toml` is written anyway. Live check, maintainer-run: Grok lists the `playwright` MCP server
- [ ] Live check with the real CLIs, maintainer-run (not part of `release-check`): `copilot mcp get playwright` shows the entry with source User and the environment values masked; in VS Code the Copilot sessions list the server once. `pi mcp list` shows `playwright` connected with 22 tools and `exposure` `codemode`; add `"exposure": "direct"` to the entry by hand and the model sees the tools (the Pi page notes this). `kilo mcp list` shows `playwright`. In each, ask a session with a model to open a local page with the Playwright tool and confirm the system Chrome opens in a fresh profile, and that no `webmcp_*` tool is listed for a page that registers one (the Cursor and OpenCode entries pass the same `--browser chrome --isolated --no-webmcp`; one launch from each settles that)
- [ ] With Codex enabled and `CODEX_HOME` customized, Copilot and Pi read `unserved` with the warning, nothing is installed for them, and Kilo is served through `~/.claude/skills`
- [ ] Appearance (dark, light, system), all four text sizes (`small`, `medium`, `large`, `extra-large`), and theme colors autosave; `r` in the appearance section resets after a confirm
- [ ] Motion `full` fades pages in, folds Compare out and shows apply progress (bar, file, elapsed); `subtle` keeps only short fades (nothing moves, no height animation); `off` (or the OS reduced-motion preference) stops every animation; there is no launch sequence and `:boot` does not exist
- [ ] Landing page selection (Overview, Library) persists and opens after app restart
- [ ] Settings has no folder chooser: no `choose…` action, no `c` hint, `c` does nothing, and `:workspace choose` is refused
- [ ] With a custom folder saved by an earlier version (seeded in an isolated profile; it holds `.riggverk/`), Settings shows it as `custom folder` and the app keeps using it across a restart, also after the old copies in it are removed (see 6b)
- [ ] `R` (and `:workspace reset`) on that folder opens a confirm that names the old folder and says its ownership records stay there; `n` or Escape changes nothing; `y` returns to the default path and status reloads; on the default folder `R` is disabled (`already the default workspace`)
- [ ] `RIGGVERK_WORKSPACE_PATH` overrides the saved path, and `R` is then refused with a reason
- [ ] Generator scripts run from the bundled copy: a modified `scripts/generate-opencode-config.py` in a saved custom workspace is not executed
- [ ] Turn a single agent off: its sidebar item, page, health calls, and agent-specific Library entries disappear, its Overview node stays but is dimmed (`off in Settings`, a dotted curve from the base only), and the other digits stay where they are
- [ ] Isolated harness files stay byte-identical after disable; restart preserves the disabled state and target selections
- [ ] Re-enable restores UI and health without installing
- [ ] Disable every harness: workspace, library, and settings stay usable
- [ ] A stale setup request for a disabled harness fails without mutation
- [ ] Full uninstall preview still includes proven artifacts of disabled harnesses
- [ ] All four text sizes usable at the minimum window size

## 9. Library

- [ ] Library shows a search field (top right), the topic tabs Rules, Skills, Agents, Docs, Configs (when on) and Packs, and the topic's items as grouped boxes of rows; `[` `]` (and `<` `>`) switch topic, `/` and `Mod+F` focus the search, the arrow keys move between rows, Enter opens one
- [ ] Click **New doc** in Docs and dismiss with Escape, then repeat with Cancel. Both return focus to **New doc**. Repeat with **Import skill** in Packs. When using `Mod+N`, focus returns to the original control.
- [ ] Opening a row drops a sheet over the Library (a dialog: focus moves in and stays, Tab does not leave it, Close, Escape and a click on the backdrop close it and focus returns to the row). A personal doc (`docs/context/`, tagged yours) opens as a textarea with **Unsaved changes** or **Saved**, Discard and Save `Mod+s`; **New doc** (the group button or `Mod+N`) asks for a title, shows `docs/context/<slug>.md` live and opens the new doc for editing
- [ ] Bundled items (bundled docs, Managed base, skills, agents, every config source) and pack skills open read-only: the reason line ("bundled with the app: read-only here") and the rendered text; no textarea opens; "Edit as my copy" appears only where the app can make a copy
- [ ] Docs: open, personal doc edit, unsaved state, save, discard, New doc, Markdown table, fenced code, code copy; bundled docs show their path inside the bundle (`docs/START_HERE.md`), and no "Bundled docs need update" banner exists
- [ ] Saving a personal doc over its existing file creates `docs/custom_<slug>-<timestamp>/` in the backup root; a symlinked doc or a linked `docs/context` folder is refused
- [ ] Quit guard: edit a personal doc in the Library sheet without saving, then press `Cmd+Q` (and, separately, click the red close button): the three-way dialog Unsaved changes appears (Save and quit, Discard, Keep editing); Keep editing leaves the app open, Discard and Save and quit end it; with nothing unsaved `Cmd+Q` quits at once. A settings change made within the last half second is saved before the app quits
- [ ] Library edits do not change what a harness install writes (installs come from the bundle)
- [ ] With a throwaway `HOME`, put an edited old copy in the data folder (for example `docs/START_HERE.md`): the Library still shows the bundled text
- [ ] Rules lists, under "Your rules files", one row per enabled harness (**Edit refinements**, or **Add refinements** with none) and, under "Base template", the Managed base; a disabled harness or rules target has no row; the Rules tab carries the filled square while a file needs a decision, and a conflict row says **Needs your decision** with **Open <harness> page ›**
- [ ] With a throwaway `HOME`: on a rules file with a block, the sheet has Refinements (the managed base dimmed and read-only above the textarea, a hint when a `## Heading` repeats one of the base), Effective (the whole file as it will read after saving) and Diff against disk ("No difference against disk." when equal); only the refinements are edited, and `Mod+s` saves; a hash of the file up to and including the END line is unchanged, `docs/rules-<surface>-<timestamp>/` holds the previous file (the sheet footer says **Backed up before saving**; a rules save writes at once, is not a setup transaction and has no Undo or History entry), and Install then reports the file current (or a base update) with the refinement count unchanged
- [ ] A rules file that is absent, has no block, has malformed markers, or is a symlink (or sits in a linked folder) is listed with its reason, read-only; a file whose managed block was edited by hand opens as a **Needs your decision** card (read-only, the file as on disk, a button to the harness page); **Open in editor** opens an existing one, also through a link
- [ ] Editing a rules file elsewhere after opening it: the save is refused as changed on disk, the file reloads with the draft kept, and a second save writes it
- [ ] With edits unsaved, switching topic, opening another item, closing the sheet and leaving through the sidebar each ask **Unsaved changes**: Discard, Keep editing, Save and continue (the save is the same backed-up save)
- [ ] With a throwaway `HOME`, **Disable** a bundled skill that other skills name (for example `security-review`): the confirm names the skill, says the next Update removes Riggverk's copies with a backup and its routing lines leave the rules block, and names the skills that reference it (`Named by delegate, security-audit`); `n` changes nothing. After `y` the row says disabled; Update removes its copies in every enabled agent with a backup and drops its routing bullet, while an edited copy stays. `z` restores the copies, but the skill stays disabled and the next Update offers removing them again. **Enable**, then Update, recreates the copies and the routing bullet. `:disable security-review` asks the same confirm and `:enable security-review` enables it without one
- [ ] **Disable all** on the Bundled heading asks once (`Disable all <n> bundled skills?`, every bundled skill), leaves a name chosen with **Use mine…**, and the next Update removes the bundled copies with a backup; **Enable all** (no question) brings them back at the following Update. On a fresh profile Overview shows Standard and the bundled count. **Packs…** opens Base and **Skills…** opens the skill list. With **None**, **Review installation** proposes no bundled skills and still includes the enabled rules and agents.
- [ ] Skill moved from a pack into the bundle: with a throwaway `HOME` installed from 2026.11.12 with a pack that ships its own `orchestrate`, and the pack still holding it, Library shows the pack's `orchestrate` as "shadowed · bundle wins"; one Update lists only an update of `orchestrate/SKILL.md` in every enabled agent's skills folder (no conflict, removal or held skill) and installs the bundle's copy; the next Update has nothing for it; a copy you edited stays and is flagged in the review
- [ ] With a throwaway `HOME` and a `~/.claude/CLAUDE.md` of your own text: Library → Rules → **Your own rules** → **From Claude Code** shows the file and its line count; the next Update shows `## Your own rules` with that text last in Codex's and OpenCode's blocks and nothing for `CLAUDE.md`; an edit of `CLAUDE.md` shows as an Update of the others; **Off** and an Update take the section out, and Undo puts it back
- [ ] No Tools icon or tool switcher exists

## Linux packages

For a release, before `publish`: the packages of the build candidate (`gh release download linux-candidate-v<version> --dir <folder>`), or those in `release/linux/` after `./scripts/release.sh build-linux` (or `release/linux-build/` from `scripts/linux-build.sh`). Start every run with a throwaway profile so your own settings are not read or written:

```bash
export HOME="$(mktemp -d)" XDG_CONFIG_HOME="$HOME/.config" XDG_DATA_HOME="$HOME/.local/share" XDG_CACHE_HOME="$HOME/.cache"
```

The oldest supported system is Ubuntu 22.04 (glibc 2.35); a distrobox gives a quick one on another distribution (`distrobox create --name riggverk-ubuntu2204 --image docker.io/library/ubuntu:22.04`, then `distrobox enter riggverk-ubuntu2204`). It shares the host's display and session bus, so a full Ubuntu 22.04 install or VM is the stronger check before a release that changes the bundle or its dependencies.

- [ ] AppImage on the build machine's distribution and on Ubuntu 22.04: `chmod +x` and run it; the window opens and renders, nothing but `atk-bridge` warnings on stderr; it runs without `libfuse2` installed
- [ ] deb on Ubuntu 22.04: `sudo apt install ./Riggverk-v<version>-linux-amd64.deb` pulls in WebKitGTK; `riggverk` starts from the shell and from the application menu; `ldd "$(command -v riggverk)" | grep 'not found'` prints nothing; `sudo apt remove riggverk` removes it
- [ ] rpm on Fedora: `sudo dnf install ./Riggverk-v<version>-linux-x86_64.rpm`; `rpm -V riggverk` prints nothing; `riggverk` starts; `sudo dnf remove riggverk` removes it
- [ ] Updates, from the second release with Linux packages on: an AppImage of the previous release in a writable folder offers the new version, Download and restart replaces the file and the new version starts; an AppImage in a folder it cannot write (for example owned by root) or one others can write (for example `/tmp`) shows "Move the Riggverk AppImage to a folder of your own that only you can write to" and no download button; a deb or rpm install shows the new version with "Download the new package from the release page" and asks for no password

## 10. Known limitations

- The `.riggverk/workspace.json` marker is not created for new users and is never removed where an earlier release wrote it; the default workspace path is `~/.config/riggverk`
- Uninstall recovery and the in-app rollback of the last install are session-scoped; they are not rediscovered after a restart even when transaction evidence remains on disk
- Opening folders uses the macOS `open` command only
- On Linux only the AppImage updates itself; a deb or rpm install is updated by installing the next package
- Python 3 must be on `PATH` for config merges and generators

## 11. Pass / fail report template

```
## Riggverk App Smoke Report

- Commit: ________
- Build command: ________
- Machine: ________
- App version: ________
- App bundle path: ________ (or "dev mode")

### Automated release-check
- [ ] `./scripts/release-check.sh` passed
- Notes: ________

### Shell and keyboard layer
- [ ] Sidebar, top bar, fixed digits, Tab order and focus ring, help, command line, list keys passed
- Notes: ________

### Install review and target toggles
- [ ] Review, cancel, apply, conflicts, stale plan, toggles passed
- Notes: ________

### Rules (Compare, Merge in updates, Keep mine)
- [ ] Block create/update, conflict, compare, merge, keep-mine passed
- Notes: ________

### Skill and agent conflicts (Compare, Keep mine, Hand back, Use Riggverk's version)
- [ ] Conflict listing, compare, keep, hand back, take bundled and its rollback, blocked files passed
- Notes: ________

### Rollback and uninstall
- [ ] Rollback, backup layout, uninstall preview, recovery passed
- Notes: ________

### New screens
- [ ] Overview, agent pages with decisions and Compare, Use Riggverk defaults, History and Undo, Library packs, Settings passed
- Notes: ________

### Cleanup of old workspace copies
- [ ] Seeded rc.1 folder: review per folder, left-in-place file, apply, `z` restore, second preview empty passed
- Notes: ________

### Codex migration
- [ ] Managed fields, user-owned model, legacy profile cleanup passed
- Notes: ________

### Settings and workspace folder
- [ ] Appearance, motion levels, landing page, workspace folder reset, harness enablement passed
- Notes: ________

### Library
- [ ] Lists and document, personal doc save and backup, rules refinements save and backup, bundled items read-only passed
- Notes: ________

### Linux packages
- [ ] AppImage (build distribution and Ubuntu 22.04), deb (Ubuntu 22.04), rpm (Fedora) start and render; updates of the AppImage and the package notice passed or skipped
- Notes: ________

### Skipped checks and residual risk
- Skipped: ________
- Residual risk: ________

### Release Decision
- [ ] Ready to share
- [ ] Not ready
```
