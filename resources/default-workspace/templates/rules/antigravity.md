## Antigravity harness

- This base is the managed block of `~/.gemini/AGENTS.md`, the global rules file Google Antigravity reads in the App, the IDE and the CLI (`agy`). Riggverk manages only the block; text below its END marker is the user's.
- Antigravity reads at most 24,000 bytes of one rules file. Keep refinements below the END marker short; Riggverk does not write a file that would pass the limit.
- `~/.gemini/GEMINI.md` is shared with the Gemini CLI and Riggverk does not touch it. Antigravity adds the rules of every global file it reads, so keep one copy of a rule.
- Skills install to `~/.gemini/config/skills` for the App, IDE and CLI. The App and CLI can also read `~/.agents/skills` at lower priority. The CLI has additional folders at `~/.gemini/antigravity-cli/skills` and `~/.gemini/skills`. Riggverk installs nothing there.
- Do not edit `antigravity-cli/settings.json` or `antigravity/mcp_oauth_tokens.json` in `~/.gemini`: they hold settings, state, and credentials. `config/agents/` holds the user's custom subagents; Riggverk installs none there.
