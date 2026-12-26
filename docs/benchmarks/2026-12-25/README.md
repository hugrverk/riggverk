# Desktop performance and instruction trials · 25 December 2026

Keep the skill presets and routing rules unchanged. The short rules were sufficient for the selection prompts. The repair prompts exposed partial gains on one task, with no fully correct repair. Treat the first setup preview as a separate performance question.

## Desktop

Compared two instrumented macOS release builds. The baseline was `v2026.12.9` (`6213e0e0`). The candidate added the local Client evidence and Project health changes in [14 source and test files](worktree.sha256). Both used the same bundle, dependencies, instrumentation and window size (1280 × 800). The machine was a Mac17,2 running macOS 27.2.1 on Apple silicon with 16 GiB of RAM.

The table reports medians of the [primary samples](desktop.csv) in milliseconds except for RSS. Each column covers eight completed launches after one warm-up. The starting group rotated across rounds. Two baseline attempts with nine clients did not finish within 40 seconds and were retried. The medians exclude those attempts and cannot establish reliability.

| Measurement | 4 baseline | 4 candidate | 9 baseline | 9 candidate |
|---|---:|---:|---:|---:|
| Overview ready | 565.3 | 570.9 | 607.1 | 590.4 |
| Startup scan settled | 654.6 | 670.4 | 697.8 | 696.3 |
| First Check | 61.0 | 63.0 | 87.5 | 89.5 |
| First Library open | 66.0 | 63.0 | 62.5 | 63.5 |
| First read-only preview | 238.0 | 338.5 | 407.0 | 442.5 |
| Idle app process RSS (MiB) | 113.5 | 113.5 | 114.4 | 114.5 |

The startup difference changed direction with the client count. Idle RSS was similar. With four clients, the first preview was slower in five of eight pairs. The nine-client result split four and four.

A follow-up with four clients alternated the order of the same builds. First preview rose from 208.5 to 302.0 ms across eight pairs, all slower. Across both four-client series, the medians were 231.0 and 323.5 ms. The median of the 16 **paired differences** was +99 ms, with 13 positive. The corresponding paired difference for revisits was +19.8 ms. We selected this follow-up after seeing the primary results.

### Preview breakdown

A separate [timing series](phases.csv) added probes to both builds and used six alternating four-client pairs after a warm-up per build. The candidate was slower in three pairs and faster in three. The first-preview paired median was 0 ms. This did not reproduce a stable slowdown.

| First call, median ms | Baseline | Candidate |
|---|---:|---:|
| Surface states within plan | 149.9 | 150.8 |
| Full Rust plan | 182.5 | 183.7 |
| Full preview invocation | 237.5 | 187.0 |
| Full preview through review DOM | 291.5 | 238.0 |

These are nested measurements. The [Rust plan](../../../src-tauri/src/commands/setup.rs#L3091) took 181–186 ms across all 12 first calls. The [invocation](../../../src/hooks/useInstallFlow.ts#L203) also includes dispatch, [work before planning](../../../src-tauri/src/commands/setup.rs#L3629) and response handling. In the CSV, `prepost` is invocation time minus plan time. It ranged from 2 to 170 ms. The remainder outside the invocation (`render`) includes frontend work and scheduling through the DOM marker. It ranged from 42 to 245 ms. Neither residual isolates a single cause.

Keep this result separate from the original pair of builds. Before changing the planner, repeat with a visible foreground window, require frame callbacks, and include two identical builds as a timing control.

### Measurement boundaries

- Every included launch required a marked temporary home. The four enabled client IDs were `codex`, `opencode`, `claude` and `antigravity`. The larger profile added `cursor`, `copilot`, `pi`, `kilo` and `grok`. Each profile had Standard skills in the three shared skill folders, no personal packs, manual update checks and motion off. The sandbox blocked the network and real user homes. These runs exclude normal external client startup.
- Startup ran from just before launching the sandbox to receipt of native markers. Overview required a valid data folder, status for the workspace and every enabled client, and the overview DOM. Scan added skill load data and a settled OpenCode probe. No animation frame arrived before the idle sample in the 48 launches. These timings describe state and DOM readiness. First paint and interaction latency remain unknown.
- RSS came from `ps` for the native app process 900 ms after scan. It excludes WebKit and other processes. The files also contain later RSS samples.
- Each launch repeated Check, Library and read-only preview three times. The WebView clock ran through the React update with new overview data, populated Library or a mounted review panel respectively. Preview used all enabled surfaces and was cancelled. No Apply ran. Suffixes 0, 1 and 2 identify calls. Revisits use the median of calls 1 and 2 within a launch. Match builds on client count and round.

## Local instruction trials

Ran Qwen 3.5 9B (`qwen3.5:9b`) locally via Ollama 0.40.23 with cloud access off. Each session started with a fresh message history, no tools, thinking off, an 8,192-token context, a 750-token output limit and temperature 0.35. Seeds were 17, 42 and 87, with jobs shuffled within each seed. The trials compare prompt text on a single model. They do not establish how a client selects or uses skills in a real checkout.

### Repair

[Repair and review results](quality.csv) use the [synthetic tasks and answer keys](fixtures.json). Each task required two JavaScript functions. The control used the common system prefix alone. The other arms appended the corresponding bundled `SKILL.md` body without frontmatter. Each first answer failed at least one of two public checks. Each retry received the previous answer and just the failed public examples. Hidden checks never appeared in the prompt.

| Instructions | First hidden passes | Final hidden passes | Library | Inventory | Checkout | Input + output tokens |
|---|---:|---:|---:|---:|---:|---:|
| Control | 47/135 | 47/135 | 6/36 | 22/48 | 19/51 | 21,623 |
| minimal-implementation | 44/135 | 48/135 | 7/36 | 30/48 | 11/51 | 24,039 |
| diagnose | 54/135 | 68/135 | 6/36 | 39/48 | 23/51 | 38,875 |

No final answer passed every check in any of the 27 sessions. The 135 observations per arm repeat 45 hidden checks on three tasks across three seeds. They are correlated. Of the 21 extra passes with `diagnose`, 17 came from inventory. It improved four task-seed pairs, tied four and lost one, at about 80% more reported tokens. The model still struggled with delayed Library responses and edits after save.

Three control calls and one `diagnose` call hit the output limit. Keeping only the five task-seed pairs with no truncation in any arm gives 22, 23 and 28 final passes out of 69 respectively. This is an exploratory sensitivity check. Token sums cover both attempts and use Ollama's prompt and evaluation counts. Cache reuse and run order can affect time and token measurements.

Each check ran with frozen arguments in a fresh JavaScriptCore process in strict mode with no host bindings, network or file writes. Exceptions, timeouts and missing answers failed the affected checks. JSON values had to match exactly, ignoring object key order. The starting implementations passed 9 of 51 checks. The references passed 51 twice. The CSV gives zero-based failed case indices, final public failures, invalid case counts and hidden passes before and after the retry.

### Review

The only role text added was the bundled `agent-specs/inspector.body.md`. The clean cart badge patch had no violations. The faulty patch ignored ID zero and merged IDs across shops. Only an exact set of violation labels counted. Reasons were unscored.

| Format | Control clean | Inspector clean | Control faulty | Inspector faulty |
|---|---:|---:|---:|---:|
| Labels and explanation | 3/3 | 1/3 | 0/3 | 0/3 |
| [Six booleans](fixed.csv) | 3/3 | 1/3 | 0/3 | 0/3 |

All three original Inspector answers on the faulty patch were truncated and invalid. Their missed and unsupported counts are blank. The second format removed truncation. Inspector identified both real defects twice, adding a spurious duplicate finding both times. It also flagged the clean patch twice. One patch pair cannot establish reviewer quality.

### Routing

[Selection results](routing.csv) cover 14 first-skill requests and four requests that should skip skills, repeated with seeds 17 and 42. Each prompt constrained the response to one of 24 Standard names eligible for implicit Codex use or `none`. No skills were executed.

| Prompt | Exact | Correct skips | Median input tokens |
|---|---:|---:|---:|
| Names | 23/36 | 6/8 | 184 |
| Names and routing | 36/36 | 8/8 | 723 |
| Names, routing and descriptions | 36/36 | 8/8 | 1,539 |

Names alone confused journey QA with browser QA and context budget with review response in both repetitions. Full descriptions added 816 median input tokens over the short rules for the same score. The requests closely follow the bundled rules. Test ambiguous, multilingual and unrelated requests on more models before shortening any catalog.

### Repeating the instruction trials

Use the baseline bundle in [resources/default-workspace](../../../resources/default-workspace) and the request strings and schemas in the fixture. Keep references and expected outputs outside the conversation. Use new histories between tasks.

- For retries, join failed public check lines from the original prompt in their original order with newlines. Keep the same seed. For fixed reviews replace the final instruction line with `fixed_suffix`.
- For routing, shuffle the sorted names with Python `random.Random(seed).shuffle`. Append the catalog under `Available skills:` to the header, then the prompt under `User request: ` on the next line. Each catalog line contains one name, optionally followed by `: ` and its frontmatter description. In both routed conditions, insert `Routing:` and the Skill routing section of `templates/sync/codex-rules.md` before the catalog. Keep non-bullet lines and bullets mentioning an available name. Match the zero-based case index to `id`.
- Compare new results on the same fixtures separately from new tasks. Next, use isolated checkouts with real test execution, more clean controls and at least one additional model. Measure complete repairs and false positives before changing defaults.
