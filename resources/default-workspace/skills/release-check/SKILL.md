---
name: release-check
description: Runs a go/no-go gate before merge or deploy with the repo's release script and rollback plan. Use when asked if a branch is ready to merge, release or deploy.
license: MIT
context: fork
agent: verifier
background: false
metadata:
  category: workflow
  risk: medium
  targets: codex, opencode, claude, cursor, copilot, pi, kilo, antigravity, grok
  related: security-review, database-migrations
---

# Release Check

Keep the gate short and evidence-based.

Done when: every required check is run or listed with a reason, blockers are separated from residual risk, and a go/no-go verdict is given.

## Process

1. Discover the repo's canonical release gate (`./scripts/release-check.sh`, `npm run verify`, CI workflow, Makefile target) and prefer running it over composing an ad-hoc list. Keep its exit status when you bound its output: a pipe such as `gate | tail` reports the status of `tail`, which is 0 even when the gate failed. Write the output to a file and read the status first (`LOG="$(mktemp)"; gate >"$LOG" 2>&1; echo "exit $? log $LOG"; tail -c 4000 "$LOG"`, as one command, since a shell variable may not survive between tool calls; use the printed path to read more), or run the pipe under `set -o pipefail` in bash or zsh. The gate's own exit code, not the last line it printed, decides pass or fail.
2. Inspect branch, git status, recent commits, and diff summary: run `git status --short --branch`, `git log --oneline -10`, `git diff --stat` (uncommitted work) and `git diff --stat <base>...HEAD` (the branch against the branch it merges into: the default branch unless the user named another; say which you used), each piped through `head -c 2000`. Skip this outside a git repository and say so.
3. Identify changed areas and risk level.
4. Check whether migrations, env changes, credentials, scheduled jobs, webhooks, or data backfills are involved. For a project with a client build:
   - When build output exists, search it for secret-key-shaped strings with a command that prints file names only (`grep -rlE`); a hit is a blocker, reported by file and key type.
   - When the app calls a paid third-party API, report whether a spending cap and a way to rotate the key are confirmed, or list both as not verified.
5. Run or list required build, lint, test, typecheck, or project verification commands not covered by the canonical gate.
6. Define manual smoke checks for the affected product surfaces.
7. Confirm rollback path or safe revert plan.
8. Report blockers separately from acceptable residual risk.

## Output

- Release scope.
- Git state.
- Commands run and results.
- Manual checks run or required.
- Migration/env risk.
- Rollback plan.
- Blockers.
- Go/no-go recommendation.

## Guardrails

- A gate whose exit status you did not capture counts as not run.
- Do not say ready unless required checks passed or gaps are explicit. Verdict is no-go if any required check failed, or was not run without a stated, accepted reason.
- Do not inspect secrets.
- Do not hide unverified manual checks.
- Do not mix deploy execution into release review unless explicitly asked.

## Harness notes

### Claude Code

- The `context: fork`, `agent: verifier` and `background` frontmatter keys are Claude Code only. Other harnesses ignore them and run this skill inline in the current session with the same steps, so nothing above depends on them.
- It runs in a forked verifier context; report the full gate result back, not a summary of intent.

Claude Code runs the commands below when the skill loads. Other harnesses show them as plain text and run the commands of step 2 themselves.

Repository state when this check loaded (reuse it for step 2 instead of running the same commands again):

- Branch and status: !`git status --short --branch 2>/dev/null | head -c 1200`
- Recent commits: !`git log --oneline -10 2>/dev/null | head -c 800`
- Working diff: !`git diff --stat 2>/dev/null | tail -4`

### Codex

- Run the gate inline by default. When the user requests delegation and the bundled `verifier` is available, use it for non-destructive checks only. Bound output as in step 1, capture exit statuses and keep the final judgment in the main thread.

### OpenCode

- Use Plan for the gate list, Build only for approved fixes, and Explore or repo-scout for read-only failure localization.
- Keep command output bounded and report skipped gates with the reason, not as passing evidence.

### Light harnesses

- Copilot, Pi, Kilo, Antigravity and Grok have no `verifier` agent or forked context. Run every step in the current session, keep output bounded, and list gates you could not run.
