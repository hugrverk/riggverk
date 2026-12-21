# Client validation

## Observed on Apple silicon, 2026-12-21

The probes ran with temporary homes, outside projects, with external network traffic blocked and loopback available. Codex was installed locally. The other binaries came from checksum-verified release archives in temporary storage. These checks cover discovery and local diagnostics. They do not prove which skill a model invokes.

| Client | Check | Result |
| --- | --- | --- |
| Claude Code 2.1.353 | Local `/context`, zero turns and zero charge | Opus and Sonnet 5.5 reported 400k. All 32 descriptions were estimated full, as were all 25 in Standard and all 9 in Base. Sonnet 4.6 and Haiku 4.5 reported 200k. They showed 7 full and 25 names for All, 8 full and 17 names for Standard, and 9 full for Base. |
| Codex 0.179.0 | `debug prompt-input`, gpt-6.1-terra | 30 names by default, 30 full with descriptions enabled and 30 shortened in the small-budget control. Both explicit-only skills stayed out. |
| OpenCode 2.6.6 | Local server skill list and `debug agents --standalone` | 32 full descriptions and the folder priority control passed. All 1,218 modelled decisions matched the resolved rules. This includes local and versioned MCP skill IDs for six bundled roles and three built-ins. No live MCP skill was executed. |
| Antigravity CLI 1.6.1 | Version and `mcp list` | No home entries after the version check. Both the empty profile and a disabled synthetic MCP server passed. Keep the existing skill path baseline until discovery is checked in the interactive clients. |
| GitHub Copilot CLI 1.0.129 | `copilot skill list` | The personal and shared agents folders were visible. The Claude folder was absent. The personal copy won a name collision. |
| Pi 1.10.0 | `get_commands` in RPC mode with extensions, MCP and session persistence off | The Pi and shared agents folders were visible. The Claude folder was absent. The Pi copy won a name collision. |
| Kilo 7.10.0 | `kilo debug skill` | 32 full descriptions. For matching names, Kilo won over both shared folders and agents won over Claude. Disabling Claude skills excluded Claude. Disabling external skills excluded both shared folders. Organization policy enforcement was outside this check. |

[Claude's auto-compact window](https://code.claude.com/docs/en/model-config#compaction-near-400k-on-a-1m-model) can differ from a model's native capacity. The probe accepts 400k and 1m for the tested 5.5 models and compares the same window across its empty, shortened and populated controls.

To repeat the three light-client checks, give each run a fresh home and empty working directory. Put a synthetic skill with a distinct ID and description marker in each of the client's own, `~/.agents/skills` and `~/.claude/skills` folders. Repeat with one shared ID and distinct description markers. For Kilo, repeat without the private copy and then with each compatibility switch separately. Keep only the marker results. Never paste resolved client configuration into reports.

Grok Build Desktop and CLI were not available for local verification. The [terminal rules](https://docs.grok.com/build/features/project-rules) and [desktop skills](https://docs.grok.com/build/agents-window/skills) describe different sources. Keep Grok's native rules outside Riggverk's write targets until the interaction with Claude compatibility has been verified.

## Observed on macOS, 2026-12-15

The runs below used throwaway homes and empty working directories. A separate macOS sandbox denied external network connections and access to the user's home outside the checkout. The scripts themselves do **not** enforce network isolation. Run only trusted client binaries in a disposable environment. Allow loopback for OpenCode 2.

```sh
python3 scripts/kit_listing_probe.py --harness claude,codex,opencode
python3 scripts/antigravity_probe.py
```

| Client | Evidence | Result |
| --- | --- | --- |
| Claude Code 2.1.332 | Local `/context` estimates, zero turns and cost | 32 descriptions estimated full on Opus and Sonnet 5.5. Sonnet 4.6 and Haiku 4.5 in 200k windows showed 9 full and 23 names. |
| Codex 0.177.3 | `debug prompt-input`, gpt-6.1-terra | 30 names by default, 30 full with descriptions enabled, 30 shortened in the small-budget control. Explicit-only policy excluded grill-me and retro. |
| OpenCode 2.5.1 | Local server skill list | Discovered 32 full descriptions and passed the folder precedence control. Prompt inclusion unknown. |
| Antigravity CLI 1.5.30 | Homebrew wrapper with auto-update disabled | `--version` returned a bare version in 0.309 s and created zero home entries. `mcp list` changed from empty to one disabled synthetic entry after creating `~/.gemini/config/mcp_config.json`. This checks configuration discovery only. |
| Antigravity App 2.40.0 | macOS bundle version | App not launched. No discovery, settings or About check. |
| Antigravity IDE | No separate IDE found in /Applications | No runtime evidence. |

The CLI wrapper itself disables updates. An update-enabled comparison and an online run remain open. The CLI help exposed no standalone skills or rules listing. Print mode can start a model turn, so these checks omit it. No client result here proves automatic invocation.

## Project checks on 15 December 2026

These additional smoke checks used synthetic working directories and the installed clients. The Codex, Claude Code and OpenCode checks used fresh homes. They were separate from the sandboxed global runs above. The CLI controls compare documented conventions with a single client version. A model reporting a marker cannot establish precedence for other versions or prove invocation.

| Project fixture | Observation |
|---|---|
| Empty directory | No project rule markers or test skills appeared in Codex or Claude Code. OpenCode returned no test skills. |
| AGENTS.md only | Codex prompt diagnostics contained the rule marker. Claude Code listed AGENTS.md in local context diagnostics. |
| AGENTS.md and CLAUDE.md | Codex retained the AGENTS marker. Claude Code listed CLAUDE.md and omitted AGENTS.md. |
| Add AGENTS.override.md | Codex switched to the override marker. Claude Code kept CLAUDE.md. |
| Distinct skills in .agents, .claude and .opencode | Codex listed the .agents skill. Claude Code listed the .claude skill. OpenCode 2 listed all three IDs. |

Claude checks used Sonnet 5.5 with local `/context` output. Each reported zero agent turns and zero charge. OpenCode returned discovery data through the local server. No user project contents were used.

An additional Antigravity CLI check used two real Neon High turns through agy with an existing subscription, temporary projects and a restricted test agent. Neither turn used tools. The empty control returned no markers. In the second project, the model reproduced three independent random markers from `AGENTS.md`, an always-on `.agents/rules/sample.md` and the description of `.agents/skills/rv-probe-sample/SKILL.md`. The prompt specified only the marker format. This is evidence for those three project sources under these conditions. It does not answer which global folders take precedence, whether the skill body was loaded or how the App and IDE behave.

## Antigravity manual checks for [#38](https://github.com/hugrverk/riggverk/issues/38)

Use a disposable OS profile or VM for each client. Changing HOME alone may leave a desktop application connected to an existing profile. Keep external network access blocked. Stop at a sign-in or model request and record the check as unverified. Never copy a real profile, settings contents, logs or credentials into the report.

1. Run `python3 scripts/antigravity_probe.py --fixtures` outside a project, with temporary storage outside the home. This creates a private temporary directory and prints its path. It starts no client.
2. Copy the contents of its `home/`, including hidden folders, into the **fresh disposable profile only**. Use `empty/` as the workspace. Record the client, version and operating system.
3. Inspect the App's Customizations → Installed → Skills & Rules, the CLI's interactive `/skills`, or the IDE's available skills view. Record each visible `rv-probe-` suffix and source. If a view is unavailable, record that separately from a missing marker.
4. Initialize a scratch Git repository in `project/`. Open that folder and record the description of `rv-probe-dup`. Remove only the synthetic CLI duplicate from the disposable profile and reopen. Record whether the workspace copy wins over config.
5. Check the rules view or CLI `/context` for `~/.gemini/AGENTS.md` and the heading `rv-probe-global-rules`. Distinguish a listed file from visible contents.
6. In the disposable App profile, compare existence, modified time and a local digest of `~/.gemini/antigravity-cli/settings.json` before and after changing a permission preset. Report only whether they changed. A change alone cannot establish that the App uses CLI settings for enforcement.
7. Discard the temporary fixture directory and disposable profile after each run.

### Expected from Google documentation, checked 2026-12-15

These pages are unversioned. Recheck each surface after client updates. A dash means the path is outside that surface's documented list.

| Marker | Global folder | App | CLI | IDE |
| --- | --- | --- | --- | --- |
| config | `~/.gemini/config/skills` | yes | yes | yes |
| cli | `~/.gemini/antigravity-cli/skills` | — | yes | — |
| shared | `~/.gemini/skills` | — | yes | — |
| agents | `~/.agents/skills` | fallback | fallback | — |
| legacy | `~/.gemini/antigravity/skills` | — | — | yes |
| claude | `~/.claude/skills` | — | — | — |

[Customization discovery](https://antigravity.google/docs/customization-discovery/?tab=cli) places both CLI-only folders above workspace skills, then personal config, then the agents fallback. Do not infer the order between the CLI-only folders. [IDE skills](https://antigravity.google/docs/skills/?tab=ide) includes the legacy folder. [Rules](https://antigravity.google/docs/rules/?tab=ide) lists the global AGENTS file. [CLI settings](https://antigravity.google/docs/cli/using/) documents the CLI file separately from [MCP configuration](https://antigravity.google/docs/mcp/).
