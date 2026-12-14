# Maintenance workflow comparison

Local measurement on 14 December 2026 for the 2026.12.7 development branch.

Adding a workflow did not improve correctness on the three detailed repairs or the primary review findings. All three folder health answers were identical.

## Repairing code

Neon High (`gemini-4-neon-high` in `agy`) received the same source and issue in a new conversation for each condition. The control used the common task prompt. The other conditions added the named skill from `v2026.12.6`. The client and its general instructions were common to all conditions. No task required access to the working tree.

Astra prepared 65 cases before the first answer. The grader used a fresh JavaScriptCore context per case with no host bindings. It checked the result outside the context and rejected changes to input data.

| Condition | Status | File count | Folder health | Total | Prompt characters |
|---|---:|---:|---:|---:|---:|
| Original code | 12/20 | 13/21 | 23/24 | 48/65 | — |
| Control | 20/20 | 21/21 | 24/24 | 65/65 | 8,377 |
| `minimal-implementation` | 20/20 | 21/21 | 24/24 | 65/65 | 15,847 |
| `diagnose` | 20/20 | 21/21 | 24/24 | 65/65 | 22,393 |
| Fixed references | 20/20 | 21/21 | 24/24 | 65/65 | — |

Prompt size sums the three supplied prompts. It excludes any implicit client context. A fixture is one check against a generated function. Each condition had only three independent repair attempts.

- **Status** used `packFileStatus` from `45d5f9b3^` in `src/lib/skillPacks.ts`. Preserve actionable skill changes when a different agent has no status.
- **File count** used `filesIn` from `59ec2dc3^` in `src/lib/installPlan.ts`. Count a config file once across key changes and creation, keeping surfaces and backup subsets separate.
- **Folder health** used `healthSummary` from `v2026.12.6` in `src/lib/skillHealth.ts`. Preserve positive evidence from a partial scan while withholding unsupported warnings.

The fixed references were `v2026.12.6` for status and file count and `06d05218` for folder health.

### Shorter issue report

The follow-up supplied a concrete double-counting report and the required function signature with fewer implementation hints. It reused the same 21 file-count cases. Keep this exploratory comparison separate from the first round.

The control and `diagnose` passed 18/21. `minimal-implementation` passed 19/21. All three treated an aggregate count as proof that the corresponding file was covered. Only `minimal-implementation` respected an explicit empty `coveredBy` list. The shorter brief left both edge cases implicit, so the one-case difference is weak evidence.

## Reviewing code

Astra graded the four anonymized answers against two historical tasks. Each answer could earn one point for each of the location, reproduction, effect and actionable test for its strongest finding. Additional claims were checked separately.

| Condition | Stale scan | Mixed ownership | Unsupported secondary findings |
|---|---:|---:|---:|
| Control | 4/4 | 4/4 | 1 |
| Inspector instructions | 4/4 | 4/4 | 1 |

Both found that a pending workspace operation could expose stale results in `useEffectiveSkillLoads`. Both recognized that `disabledRow` incorrectly implied all copies would be removed. Both also proposed changing a display name incorrectly. At `v2026.12.6`, `src/lib/harnessInstallation.ts` maps the internal ID `cursor` to Grok Build desktop and `src-tauri/src/skill_loads.rs` emits the duplicate flag for that client.

## Checking the context estimate

The bundled names and descriptions measured 1,502 characters in Base only, 4,225 in Standard and 5,436 in All bundled. Personal skills, client formatting, paths and other sources are outside these numbers.

A local [Claude Code](https://code.claude.com/docs/en/skills) 2.1.332 check used Sonnet 4.6 in a 200k window with Standard in fresh test homes. An empty control saw no kit skills. Each `/context` result reported zero model turns and zero charge. The probe estimated 9 of 25 full descriptions at default, none at a fixed 2,000 characters, 9 at 8,000, 22 at 10,000 and all 25 at 16,000. The client shares its budget with other entries. This result is specific to the tested setup.

## Decision

Keep the presets unchanged. These comparisons test extra prompt text in one client. They do not measure automatic skill selection, interactive debugging, agent tool use or repeated success rates. Before changing the default, repeat with new issues, varied repositories, tool access in isolated checkouts and multiple runs per condition. Include negative controls and check false findings against the full repository.
