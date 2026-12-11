---
name: zoom-out
description: Use when code is unfamiliar, before changing it, or when asked how an area fits together or where something is used. Maps the code, its callers, dependencies and data flow.
license: MIT
metadata:
  category: architecture
  risk: low
  targets: codex, opencode, claude, cursor, copilot, pi, kilo, antigravity, grok
  related: diagnose
---

# Zoom Out

Give the map before changing code. Read-only: do not edit files.

Done when: callers and dependencies are cited as file:line and the next action names exact files.

## Process

1. Identify the local code or behavior under discussion.
2. Trace callers, dependencies, data flow, and external effects.
3. Explain how this area fits into the larger system.
4. Note constraints from tests, docs, config, APIs, storage, or deployment.
5. Identify risks and safe next steps.

Stop once callers, dependencies, and the next action are cited; do not widen into a redesign or a full-repo survey.

## Output

- Local responsibility.
- Upstream callers and downstream dependencies, as file:line.
- Relevant data or state flow.
- Risk points.
- Smallest safe next action.
