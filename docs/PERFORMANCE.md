# Performance checks · 2026.12.8 development

Measured on macOS, 15 December 2026. These observations cover IPC volume and production bundle sizes. Wall-clock startup, resident memory and client execution time are not inferred from them.

## Startup and Check

Five fresh Chromium pages per version after one warm-up, alternating order. Used two temporary Git archives with the same dependencies, the default demo profile and a counter around the mock IPC handler. Recorded command names only. Every run had the same counts.

| Action | v2026.12.7 | 15f0de2e |
|---|---:|---:|
| Start | 32 | 32 |
| Check | 17 | 17 |
| Open Project health and enter a path | — | 0 |
| Explicitly inspect the folder | — | 1 |

Start and Check each requested the global skill scan once. The new project read is separate. Its backend caps bytes and directory entries and does not walk the repository.

## Library refresh

Two deterministic tests in `src/hooks/useLibraryController.test.ts` exercise the real hook against mocked commands. A superseded bundled read now stops before pack and choice discovery. A superseded pack read stops before choice discovery, even after a failure.

| Scenario | Before | After |
|---|---:|---:|
| Two simultaneous skill refreshes | 6 | 4 |
| Data folder changes while a pack read fails | 3 | 2 |

Existing requests finish normally. A single uncontested refresh still makes three calls. Avoid reusing ownership or disabled-skill decisions across independent setup operations.

## Initial JavaScript

Built clean source archives with Vite and the same dependency tree. Summed the raw bytes of scripts and JavaScript module preloads in `dist/index.html`. The table includes the shared motion module when preloaded. Gzip uses level 6 on each file separately.

| Source | Initial bytes | Gzip bytes |
|---|---:|---:|
| v2026.12.7 | 563,418 | 174,434 |
| First build with Project health | 577,502 | 178,498 |
| Load the project view when opened | 565,777 | 175,905 |

Deferring the view saves 11,725 initial bytes relative to the eager build. The resulting entry set is 2,359 bytes larger than v2026.12.7. Styles, lazy modules and the native executable are outside this metric.

## Reliability

The two rules tests waiting for a setup guard now fail after ten seconds instead of retrying indefinitely. This limit applies to tests only. Use the repository gate for serial Rust contract tests. These fixtures can mutate the process environment.

The Tauri smoke left a temporary npm cache once after a successful run. Its command-handler subprocess now sets `npm_config_offline=true`. The smoke checks MCP configuration and does not need to fetch npm packages. This applies only to npm in the test process and its descendants. It does not impose a network sandbox.

On this Mac the Rust smoke took 5.81, 6.11 and 5.24 seconds under normal conditions, versus 3.37, 3.24 and 2.62 seconds with the npm offline setting. All six repetitions passed and left no test profile after five seconds. The original cleanup race was intermittent, so these runs cannot establish that it is gone.
