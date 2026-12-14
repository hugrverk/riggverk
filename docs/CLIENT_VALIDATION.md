# Client validation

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
