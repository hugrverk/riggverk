# Riggverk journeys

User stories for `journey-qa`, walked in the real app. `APP_RELEASE_SMOKE.md` stays the full manual checklist; these are the journeys a release must not break.

App: a built Riggverk bundle (`npx tauri build`, or the release download). Open it from a shell with `open -n --env HOME=<temp home> --env PATH=/usr/bin:/bin:/usr/sbin:/sbin <path>/Riggverk.app`, and confirm with `ps -E -p <pid>` that it runs with that home before the first click.
Isolation: a new, empty temp home per run. No real agent folders, accounts or tokens. Undo or remove the temp home after the run.

## J1 Install everything on a fresh machine, then undo it

Preconditions: an empty temp home.

1. Launch the app → the Overview says `Nothing is set up yet.`, the sidebar shows the version, and no `~/.config/riggverk` exists in the temp home.
2. Look at the choice beside Install everything → `Bundled skills: all <n>` with All, Choose… and None.
3. Press Install everything → the review lists creates for the agents' rules, skills and agents, with no conflict.
4. Apply → the Overview says `Everything is set up.` and nothing is pending.
5. Check the temp home → `~/.claude/skills` holds every bundled skill, and no `~/.config/playwright-mcp/config.json` exists.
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
