# Riggverk journeys

User stories for `journey-qa`, walked in the real app. `APP_RELEASE_SMOKE.md` stays the full manual checklist; these are the journeys a release must not break.

Use a built Riggverk bundle in an isolated test home as described in [APP_RELEASE_SMOKE.md](../APP_RELEASE_SMOKE.md). Verify the temporary data folder in the app before the first write. Do not print the process environment.
Isolation: a new, empty temp home per run. No real agent folders, accounts or tokens. Undo or remove the temp home after the run.

## J1 Review installation on a fresh machine, then undo it

Preconditions: an empty temp home.

1. Launch the app → the Overview says `Nothing is set up yet.`, the sidebar shows the version, and no `~/.config/riggverk` exists in the temp home.
2. Check the choice beside Review installation → the selected count matches Standard in `src/lib/skillPackages.json`.
3. Press Review installation → the review lists creates for the agents' rules, skills and agents, with no conflict.
4. Apply → the Overview says `Everything is set up.` and nothing is pending.
5. Check the temp home → `~/.claude/skills` holds the Standard skills and no `~/.config/playwright-mcp/config.json` exists.
6. Press Undo last update and roll back → the Overview says `Nothing is set up yet.` again, and the files the install created are gone.

Done when: the install and the undo both leave the state the Overview reports.

## J2 Bring your own skill to the other agents

Preconditions: an empty temp home with your own skill at `~/.claude/skills/tdd/SKILL.md` (a `tdd` that differs from the bundled one). Run J1 steps 1-4 first.

1. Library → Packs → Import skill…, path `~/.claude/skills` → `1 skill found` and a line that the copies Riggverk installed were left out.
2. Import `tdd` under its own name → the row reads shadowed, with Re-import…, Remove import and Use mine….
3. Use mine… and confirm, then Update all → the review updates `~/.agents/skills` (one skill, from imported) and has no operation for `~/.claude/skills/tdd`.
4. Apply, then check the temp home → `~/.agents/skills/tdd/SKILL.md` is your `tdd`, and `~/.claude/skills/tdd/SKILL.md` is unchanged.
5. Edit your original, then Re-import… on the row → the dialog shows `update` with the diff of your edit.

Done when: the other agents have your skill and the original folder was never written.

## J3 Your own rules in every agent

Preconditions: an empty temp home with `~/.claude/CLAUDE.md` holding a few lines of your own and no Riggverk block. Run J1 steps 1-4 first.

1. Library → Rules → Your own rules → From Claude Code → Use → the row shows `~/.claude/CLAUDE.md` and its line count.
2. Update all → the review updates the Codex and OpenCode rules files and nothing else.
3. Apply, then check the temp home → `~/.codex/AGENTS.md` ends its Riggverk block with `## Your own rules` and your lines; `~/.claude/CLAUDE.md` is unchanged.
4. Add a line to `~/.claude/CLAUDE.md`, press Check, then Update all → the review again updates exactly the Codex and OpenCode rules files.

Done when: your text reaches the other agents and the source file is never written.

## J4 Inspect a skill and resume a cancelled review

Start with Standard installed in a temporary home.

1. Select Codex in Overview and choose Skill health → Library opens Packs with the Codex folder.
2. Filter for `grill-me` and open the name → the source policy shows `$grill-me` for Codex and On request for Claude.
3. Go back and choose Base only → the draft shows the pending choices and Review selection stays visible.
4. Save and preview, then cancel file review → the files still match Standard.
5. Return to Packs → Base only is saved and Review file changes opens a new preview.
6. Apply → the skill folders contain Base and preserve personal files.
7. Undo → the files return to Standard, the saved choice stays Base only, and the next review is available.

Done when the saved choice and file status agree with each step and no personal file changes.
