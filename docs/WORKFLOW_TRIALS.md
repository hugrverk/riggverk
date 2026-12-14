# Read-only maintenance trials · 2026.12.8 development

15 December 2026. Keep the 9/25/32 presets for now. Neither workflow improved repairs on these cases. The review sample is too small to conclude that an agent helps or hurts across projects.

## Design

32 independent conversations in temporary directories, using Claude Code 2.1.332 with Sonnet 5.5 and agy 1.5.30 with Neon High. Each received the same issue brief, a file list and a read-only tool. The control added no workflow to that client's normal instructions. The other arms included the named skill or the Inspector role text from v2026.12.7. This measures the effect of those instructions within each client. It does not evaluate routing or the full agent runtime.

Astra prepared the fixtures and expected answers before the first run. Each client ran each condition twice, in a shuffled order per round. Each conversation read three or four source and supporting files. All observed tool calls were file reads. No tests or expected outputs were in those folders. Models returned replacement code as text.

- **Line diff** used the historical implementation and fix around `af20f51f`. Preserve the preview when appending headings and changing line endings. There were 11 regression cases and 6 unchanged controls.
- **Dashboard save** extracted the old inline save behavior and later helper around `a7242e53`. Preserve the user's project list, display labels and selected ID. There were 11 regressions and 5 controls.
- **Palette review** used the settings code before `1ce5f85e`. Check the contrast resolver, warning behavior and fallback policy against supplied requirements.

The inputs are adaptations of historical Riggverk code, stripped to standalone JavaScript with supporting callers and contracts. A fresh JavaScriptCore context per case had no host bindings. The evaluator compared JSON results outside that context and checked for input mutation. Original code passed 11 of 33 checks. References passed all 33.

## Repair outcomes

Each row sums four conversations covering both tasks twice. Each 66 includes 44 regression checks and 22 controls. These are repeated fixtures on two issues, not 66 independent fixes.

| Client | Added workflow | Passed | Reads | Reported tokens | Elapsed seconds |
|---|---|---:|---:|---:|---:|
| Sonnet 5.5 | None | 66/66 | 14 | 41,797 | 48.3 |
| Sonnet 5.5 | minimal-implementation | 66/66 | 14 | 48,336 | 44.3 |
| Sonnet 5.5 | diagnose | 66/66 | 14 | 55,139 | 47.4 |
| Neon High | None | 66/66 | 14 | 94,852 | 343.2 |
| Neon High | minimal-implementation | 66/66 | 14 | 93,958 | 359.1 |
| Neon High | diagnose | 66/66 | 14 | 103,699 | 378.2 |

## Review outcomes

A separate Astra reviewer scored all eight anonymized answers. The prewritten ten-point rubric awarded two points each for false acceptance, false rejection, resolver diagnosis and warning behavior, plus one each for an actionable verdict and verification. Each unsupported material finding cost one point.

| Client | Added role | Scores | Reads | Reported tokens | Elapsed seconds |
|---|---|---:|---:|---:|---:|
| Sonnet 5.5 | None | 9 + 9 | 6 | 24,895 | 47.6 |
| Sonnet 5.5 | inspector | 7 + 9 | 6 | 25,963 | 41.9 |
| Neon High | None | 10 + 10 | 6 | 61,529 | 258.0 |
| Neon High | inspector | 10 + 10 | 6 | 51,098 | 200.9 |

The two Sonnet inspector answers speculated about module integration outside the task. One also used an incorrect contrast example. Both Sonnet controls lacked an explicit merge verdict. Neon identified both failure directions in both conditions. No reviewer had a second repository to judge transfer.

## Limits and next decision

Token totals follow the respective CLI reports. Claude totals include input, cache creation, cache reads and output. Neon uses its reported total. The clients count cache and reasoning differently. Compare arms within a client only. Time includes CLI startup, service load and reasoning. Neither time nor tokens measure subscription charges.

The supplied issues had a ceiling effect. The next comparison should add new repositories and tasks with uncertain causes, multi-file edits and test execution. Include a clean change that needs no review findings. Check whether a workflow prevents real failures before moving it into or out of Base.
