---
name: release-check
description: Use when deciding whether to merge, ship or deploy. Check the exact release commit, tests, artifacts and rollback plan before a go/no-go verdict.
license: MIT
metadata:
  category: workflow
  risk: medium
  targets: codex, opencode, claude, cursor, copilot, pi, kilo, antigravity, grok
  related: security-review, database-migrations
---

# Release Check

Run the gate inline by default. Only when the user requests delegation, use an available verifier for non-destructive checks. Capture exit statuses and keep the final judgment in the main thread.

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

### OpenCode

- Use Plan for the gate list and Build only for approved fixes. Use Explore or repo-scout for read-only failure localization only when the user requests delegation.

### Light harnesses

- Copilot, Pi, Kilo, Antigravity and Grok have no bundled `verifier`. Run every step in the current session, keep output bounded, and list gates you could not run.
