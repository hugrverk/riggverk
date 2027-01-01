---
name: implementation-plan
description: Breaks multi-step or cross-file work into verifiable slices. Use when changes span several files or scope needs slicing. Not for writing the code (minimal-implementation).
license: MIT
metadata:
  category: planning
  risk: low
  targets: codex, opencode, claude, cursor, copilot, pi, kilo, antigravity, grok
  related: context-budget
  source: https://github.com/obra/superpowers (writing-plans, MIT)
---

# Implementation Plan

Make the plan clear enough for a coding agent with no project memory to execute safely; optimize for small diffs, verification, and low rework.

Scale to the task: for one or two files, a short list (goal, files, verification) is enough; use the full Output sections only for multi-slice or high-risk work.

Done when: every slice lists its files and a falsifying check (a command, or a manual check with its expected result), and unknowns are listed as blockers instead of assumptions.

## Process

1. **Confirm scope.**
   - Restate goal.
   - Identify non-goals.
   - Call out DB/migration status when relevant.
   - Stop if the task is too broad and split it.

2. **Inspect repo reality.**
   - Read relevant files before planning.
   - Prefer existing patterns.
   - List files likely to be changed.
   - Do not invent APIs, routes, components, or commands.

3. **Slice the work.**
   - Each slice should be independently useful and verifiable.
   - Prefer small vertical slices over broad layer-by-layer work.
   - Each slice should include:
     - goal
     - files to inspect or change
     - exact implementation steps
     - verification command or manual check
     - commit message suggestion if useful

4. **Avoid placeholders.**
   - Do not write placeholder markers or vague chores such as generic test or error-handling steps.
   - If information is missing, name the missing fact and ask or mark it as a blocker.
   - Do not say "similar to previous task"; repeat necessary detail.

5. **Verification plan.**
   - Start with the narrowest useful command.
   - Add broader checks only when risk justifies it.
   - For frontend work, name the route, the viewports and the visual check; mark any that cannot run as a blocker.
   - For DB or schema work, explicitly state migration and rollback considerations.

## Output

- Goal
- Non-goals
- Assumptions (stated or verified facts only)
- File map
- Slices
- Verification plan
- Risks and blockers

## Guardrails

- Do not plan broad rewrites unless explicitly requested.
- Do not bury risky changes inside a large slice.
- Do not treat the plan as verified implementation.

## Harness notes

### Claude Code

- Use `advisor` only when the user requests delegation and context is short or compacted, at most once per unresolved high-risk decision.
