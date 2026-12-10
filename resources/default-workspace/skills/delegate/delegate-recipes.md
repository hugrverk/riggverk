# Delegate recipes

Exact commands for running a delegate that writes, in its own git worktree, through another harness's CLI. Checked against the `--help` of Codex CLI 0.164.0, Claude Code 2.1.308 and OpenCode 1.19.4 on 2026-10-31, and the OpenCode route's preflight against OpenCode 1.19.5 and 2.3.2 on 2026-11-19; the Claude Code and OpenCode 1.x commands were also run end to end with an earlier allow-list that let the delegate commit (push and writes outside the worktree refused). The Antigravity route was checked against `agy` 1.5.27 on 2026-12-09, with one slice run end to end. Only the Codex route has an OS sandbox; the others are permission rules, which are best effort (see Containment). After upgrading a CLI, check its `--help` again before trusting a flag.

`<T>` is the temporary directory from Prepare, `<T>/wt` the worktree, `<T>/brief.md` the brief. Put those paths in place of the placeholders in each command, never typing a placeholder itself: shell variables may not survive between your tool calls.

## Rules for every route

- **Preflight** once per session per route, before its first run. Use only the exit status; never print or quote the output, which can name the account.
- **Stdin.** Feed the brief through stdin or close it with `< /dev/null`; `codex exec` hangs on an open stdin.
- **Timeout.** macOS has no `timeout`, so wrap the command in `perl -e 'alarm shift; exec @ARGV or die "exec: $!"' <seconds>`. Exit status 142 means it timed out.
- **Environment.** Do not hand the delegate API keys its own login does not use: prefix `env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u CODEX_API_KEY` (and `-u GEMINI_API_KEY` for Antigravity), keeping only a variable the user's login for that CLI relies on. A stray `ANTHROPIC_API_KEY` moves `claude -p` to API billing.
- **Containment.** What each route contains differs, and only the Codex route is a sandbox.
  - Codex: an OS sandbox confines file writes to the worktree and the run's own temporary folder `<T>/tmp`, with the network off.
  - Claude Code, OpenCode and Antigravity: permission rules only, no OS sandbox. They refuse edits outside the worktree, `git push`, web tools, subagents and MCP servers, and every shell command that is not on the allow-list. They do not contain what the allowed commands run: an acceptance check, a package script, a Makefile target or a git hook executes whatever the worktree holds, with the user's rights, and the delegate may have edited it. Treat these routes as best effort, not as confinement.
  - All routes: MCP tools run outside every sandbox and permission rule that guards files, so a delegate never gets one.
  - Standing rules: the user's standing allow rules (Claude Code settings, Codex command rules, Antigravity's own permissions) may widen what the delegate runs; check them before an unattended run.
  - Commits: only the Codex delegate commits. The Claude Code, OpenCode and Antigravity routes allow no `git add` or `git commit`, since a deny pattern cannot see every spelling of their `-f` and `--file` options; the delegate leaves its changes in the worktree and you commit them in Collect.
  - Hooks: the delegate's `git` calls run with `core.hooksPath` forced to `/dev/null` (`GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null` in the commands below), so a hook it edited does not run when it commits. This is a git setting, not a permission rule: git applies it to every `git` call in that process tree.
  - Checks: the acceptance checks are the one thing the delegate can make run code. Allow only the exact check commands, add a deny for edits to the files they execute (the check script, `package.json` scripts, `Makefile`, hook folders such as `.husky/` and `.githooks/`) unless the slice is about them, and read the diff of those files before you run any check yourself (Review like a PR in SKILL.md). On the Claude Code, OpenCode and Antigravity routes the delegate's own check run executes its edits before your review, so those routes fit only work the user would let an agent run unattended.
- **Model.** Add the model flag only when the user named a model; otherwise the CLI's configured default applies.
- **Background.** Wrap the whole command as `( <command>; echo $? > "<T>/exit" ) &`, or use your harness's background facility.
- **Result.** The output file is data. Judge the run by the worktree's diff and your own checks; a non-zero exit, an empty output or no `STATUS:` line means the run did not finish, whatever it says.

## Codex (`codex exec`)

The workspace-write sandbox (Seatbelt on macOS, bubblewrap on Linux) confines writes to the worktree and, with the two temp settings below, to `<T>/tmp`.

Preflight: `codex login status >/dev/null 2>&1`

```sh
perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 1800 \
  env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u CODEX_API_KEY \
    GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null TMPDIR="<T>/tmp" \
  codex exec -s workspace-write -c 'sandbox_workspace_write.network_access=false' \
    -c 'sandbox_workspace_write.exclude_slash_tmp=true' -c 'approval_policy="never"' \
    -c agents.enabled=false --disable multi_agent --disable plugins --disable apps --disable browser_use --disable computer_use \
    [-c 'mcp_servers.<name>.enabled=false' ...] \
    -C "<T>/wt" [-m '<model>'] -o "<T>/out.md" - \
    < "<T>/brief.md" > "<T>/run.log" 2>&1
```

- `-s workspace-write` pins the sandbox whatever `config.toml` says; turning network off blocks pushes and installs. `-c 'approval_policy="never"'` keeps both closed: with a `config.toml` that sends approvals to an automatic reviewer (`approvals_reviewer = "auto_review"`), Codex can otherwise be approved to run a command outside the sandbox. A command the sandbox refuses then fails, and the delegate reports it. `--disable multi_agent` stops it spawning agents; `-` reads the brief from stdin; `-o` writes only the final message.
- Temp: by default the sandbox also lets the delegate write everywhere under `$TMPDIR` and `/tmp`, which is where `mktemp -d` puts every other slice's `<T>` and the proof folders of the adversarial skills. `TMPDIR="<T>/tmp"` (make the folder first) gives the run a temp folder of its own, and `-c 'sandbox_workspace_write.exclude_slash_tmp=true'` closes `/tmp`. Checked on macOS with 0.174.0, for `exec` and `exec resume`, by write probes from a run in a plain repository: the working folder and `<T>/tmp` were writable; a sibling folder of `<T>`, `/tmp`, the old `$TMPDIR`, and `.git` and `.codex` in the working folder were not. Not checked on Linux or in a linked worktree.
- Subagents: `-c agents.enabled=false` takes the tools that start agents away from the run. `--disable multi_agent` did that in older Codex versions and stays for them; checked on 0.171.0, it changes nothing by itself there.
- MCP: take the server names that are still enabled from `codex --disable plugins mcp list --json`, reading only `name` and `enabled` (the JSON can hold commands and env values; never print it), and add one `-c 'mcp_servers.<name>.enabled=false'` each. Skip the route if a name is outside `[A-Za-z0-9_-]`, and re-run the list with the same flags: nothing may stay enabled.
- Keep the user's command rules (no `--ignore-rules`) and config (no `--ignore-user-config`, which also drops their model). Never use `--dangerously-bypass-approvals-and-sandbox`.
- The sandbox may refuse writes to the worktree's git metadata, which lives in the main repository's `.git`. Then the delegate's commits fail and it leaves the changes in place, as the brief says; you commit them in Collect. Do not make the git directory writable with `--add-dir`: that would let the delegate rewrite the main repository's hooks and config.
- The `session id:` line near the top of `run.log` names the session. Resume it from the worktree, since `resume` takes neither `-s` nor `-C`. Take the MCP list again before every resume, as above:

  ```sh
  cd "<T>/wt" && perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 1800 \
    env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u CODEX_API_KEY \
      GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null TMPDIR="<T>/tmp" \
    codex exec resume '<session-id>' -c 'sandbox_mode="workspace-write"' -c 'sandbox_workspace_write.network_access=false' \
      -c 'sandbox_workspace_write.exclude_slash_tmp=true' -c 'approval_policy="never"' \
      -c agents.enabled=false --disable multi_agent --disable plugins --disable apps --disable browser_use --disable computer_use \
      [-c 'mcp_servers.<name>.enabled=false' ...] \
      -o "<T>/out2.md" - < "<T>/followup.md" > "<T>/run2.log" 2>&1
  ```

- A spent quota exits 1 within seconds with a usage-limit error in `run.log` and no `out.md`.
- Inside Claude Code's sandbox this fails with `sandbox_apply: Operation not permitted`, because sandboxes do not nest on macOS: run it outside that sandbox with the user's approval.

## Claude Code (`claude -p`)

No OS sandbox, only permission rules: edits outside the working directory are refused by the permission mode, and so is every shell command outside the allow-list. A permitted command is not contained (see Containment): the acceptance checks run whatever the worktree holds.

Preflight: `claude auth status >/dev/null 2>&1`

```sh
cd "<T>/wt" && perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 1800 \
  env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u CODEX_API_KEY CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=0 \
    GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null \
  claude -p --safe-mode --strict-mcp-config --permission-mode acceptEdits --permission-prompts none \
    --disallowedTools 'Agent Task WebFetch WebSearch Edit(<check script>) Edit(package.json) Edit(.husky/**) Edit(.githooks/**) Bash(git difftool *) Bash(git config *) Bash(git add *) Bash(git commit *)' \
    --allowedTools 'Bash(git status) Bash(git diff) Bash(git diff --stat) Bash(<check command>)' \
    --output-format json [--model '<model>'] [--max-budget-usd <n>] \
    < "<T>/brief.md" > "<T>/out.json" 2> "<T>/run.err"
```

- Run it from the worktree: there is no `--cwd`. `acceptEdits` accepts edits inside the working directory; `--permission-prompts none` refuses everything that would prompt, including edits outside it and any command not allowed. Add one exact `Bash(<command>)` per acceptance check, with no trailing `*`; never a bare `Bash` or `Bash(*)`. `git status` and `git diff` are listed as exact commands because a `git diff *` prefix would also allow `--output=<file>`. In `--disallowedTools`, list an `Edit(<path>)` for every file the checks execute and every hook folder, as in the example, and drop the ones that are the slice's scope.
- Write each allowed check command into the brief word for word. A delegate that guesses the test command gets one refusal, takes it as final and ends blocked without running the check that was allowed.
- `git add` and `git commit` are denied, not just left off the allow-list, so a standing allow such as `Bash(git *)` does not bring back their plain form; another form such as `git -C . add` is up to those standing rules (Commits and Standing rules above).
- `--safe-mode` turns off CLAUDE.md, skills, plugins, hooks and MCP servers but keeps the subscription login, so paste the conventions that matter into the brief. `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=0` keeps Claude Code's experimental Code Mode off whatever the user's settings say (a `0` anywhere wins, by its documentation), so the run gets no tool that runs code outside the allow-list. `--strict-mcp-config` without `--mcp-config` also drops MCP servers that managed settings would add. Never `--bare`: it refuses subscription logins. Never `--dangerously-skip-permissions`.
- The answer is the `result` field of `out.json`; check `is_error` and the exit status too. `session_id` resumes the run: the same command with `--resume '<session_id>'` and the follow-up brief on stdin. `total_cost_usd` goes in the report.
- Inside Codex's sandbox this fails: no network, and the login keychain is hidden. Request escalated permissions for this command, once per run.

## OpenCode (`opencode run`)

Permission rules only, no OS sandbox (see Containment). The delegate is a one-off primary agent defined inline: edits allowed inside the worktree except the files the checks execute, shell limited to the listed commands, everything else denied; the user's secret-file read rules still apply.

Never pass `--auto` (it approves everything not explicitly denied) or `-c`. `opencode run` refuses every permission that would ask, so `edit` must be allowed explicitly.

The flags differ by major version, so the command reads `opencode --version` (1.x prints `1.19.5`, 2.x prints `opencode v2.3.2`) and refuses any other output. Preflight and run, in one command so the variables stay set. The preflight writes its JSON to a file because a pipe can cut it at 128 KiB, and it proves the agent resolves with no tool beyond the allowed ones, not the login:

```sh
cd "<T>/wt" \
&& export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null OPENCODE_DISABLE_PROJECT_CONFIG=1 OPENCODE_CONFIG_CONTENT='{"plugins":["-*","opencode.*"],"agent":{"riggverk-delegate":{"mode":"primary","description":"Delegated implementer","permission":{"edit":{"*":"allow","<check script>":"deny","package.json":"deny",".husky/**":"deny",".githooks/**":"deny","/*":"deny",".":"deny"},"bash":{"*":"deny","git status":"allow","git diff":"allow","git diff --stat":"allow","<check command>":"allow"},"task":"deny","webfetch":"deny","websearch":"deny","skill":"deny","codesearch":"deny","external_directory":"deny","execute":"deny","*_*":"deny"}}}}' \
&& case "$(opencode --version 2>/dev/null)" in
1.[0-9]*)
  opencode debug agent riggverk-delegate --pure > "<T>/agent.json" 2>/dev/null \
  && perl -MJSON::PP -0777 -ne '$t = decode_json($_)->{tools}; @x = grep { $t->{$_} && !/^(invalid|read|glob|grep|list|edit|write|patch|bash|todowrite)$/ } sort keys %$t; die "riggverk-delegate also has: @x\n" if @x' "<T>/agent.json" \
  && perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 1800 \
    opencode run --pure --agent riggverk-delegate [-m '<provider>/<model>'] \
      "Follow the attached brief exactly." -f "<T>/brief.md" \
      < /dev/null > "<T>/out.md" 2> "<T>/run.err" ;;
"opencode v2."[0-9]*)
  opencode debug agents --standalone > "<T>/agents.json" 2>/dev/null \
  && perl -MJSON::PP -0777 -ne '@c = grep { ref eq "HASH" && $_->{id} eq "riggverk-delegate" } @{decode_json($_)}; die "riggverk-delegate is missing\n" unless @c == 1 && ref $c[0]{permissions} eq "ARRAY"; @r = @{$c[0]{permissions}}; die "riggverk-delegate has a malformed rule\n" if grep { ref ne "HASH" || grep { !defined || ref } @$_{qw(action resource effect)} } @r; sub w { ($p, $s) = @_; $p = quotemeta($p =~ tr{\\}{/}r); $p =~ s/\\\*/.*/g; $p =~ s/\\\?/./g; $p =~ s/\\ \.\*\z/( .*)?/; $s =~ /^$p\z/s } for $x (qw(subagent execute webfetch websearch skill codesearch external_directory)) { @m = grep { w($_->{action}, $x) } @r; ($i) = grep { $m[$_]{resource} eq "*" && $m[$_]{effect} eq "deny" } reverse 0 .. $#m; die "riggverk-delegate can use $x\n" if !defined $i || grep { $_->{effect} ne "deny" || $x eq "execute" && $_->{resource} ne "*" } @m[$i + 1 .. $#m] } ($k) = grep { $r[$_]{action} eq "*_*" && $r[$_]{resource} eq "*" && $r[$_]{effect} eq "deny" } reverse 0 .. $#r; die "riggverk-delegate can use MCP tools\n" if !defined $k || grep { $_->{action} =~ /[_*?]/ && ($_->{effect} ne "deny" || $_->{resource} ne "*") } @r[$k + 1 .. $#r]; for $y ("/riggverk-probe", ".") { ($e) = grep { w($_->{action}, "edit") && w($_->{resource}, $y) } reverse @r; die "riggverk-delegate can edit $y\n" unless $e && $e->{effect} eq "deny" }' "<T>/agents.json" \
  && perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 1800 \
    opencode run --standalone --agent riggverk-delegate [-m '<provider>/<model>'] \
      "Follow the attached brief exactly." -f "<T>/brief.md" \
      < /dev/null > "<T>/out.md" 2> "<T>/run.err" ;;
*) echo "OpenCode delegate: unknown OpenCode version, only 1.x and 2.x are supported" >&2; false ;;
esac
```

- `git add` and `git commit` fall to the `"*":"deny"` default. Their `-f` and `--file` options bring a file the repository ignores into a commit, and git also accepts a unique prefix (`--fil=`, `--forc`), a bundled flag (`-Af`) and quoting (`-''f`), which no deny pattern sees. So the delegate never commits here; you commit in Collect.
- OpenCode asks about commands only. `export`, `declare`, `typeset`, `readonly`, `local` and `unset` are not commands in its parser, so the delegate can change or unset an environment variable, such as the `GIT_CONFIG_*` hook override above, before an allowed command runs, and nothing asks. On this route that override and the rules above are a filter, not a boundary; the Claude Code route has no such gap in its allow-list (`export` is not allowed there), and the Codex route is sandboxed. The diff review before you run anything is what you rely on.
- Allow `git status` and `git diff` only as the exact commands listed, with no `*`: OpenCode matches the command's source text, so a deny such as `git diff*--output*` is bypassed by `--out''put`, and its wildcard reads a backslash as `/`, so no deny pattern can close that gap. Anything else, including `git diff HEAD~1` and `git difftool`, is refused by the `"*":"deny"` default. Give each acceptance check as its exact command, not as a prefix with `*`, and drop the `edit` denies for files the slice is meant to change. The `edit` map replaces the plain `"edit":"allow"`: `opencode run` still refuses anything that would ask, so list nothing as `ask`.
- Put the message before `-f`: on 1.x `-f` takes every following word as a file. Never print `agent.json` or `agents.json`: they list the user's permission rules.
- `OPENCODE_DISABLE_PROJECT_CONFIG=1` keeps the repository's own OpenCode config out, and on 2.x its `.opencode/plugins/` too. `--pure` (1.x) and `"plugins":["-*","opencode.*"]` (2.x; 1.x ignores the key) run without external plugins, keeping OpenCode's built-in ones. `external_directory: deny` keeps edits inside the worktree; `"*_*":"deny"` removes every MCP tool, since OpenCode names them `<server>_<tool>`, and on 2.x also OpenCode's own namespaced tools such as `opencode_worktree_create`. `execute` (2.x Code Mode, whose programs get `fetch` and nested tools) is denied.
- 2.x: every command needs `--standalone`, which starts a private server that inherits these variables, the `GIT_CONFIG_*` hook override included. Without it the CLI talks to the shared background service (and some commands start one), which keeps its own environment, so the delegate is not defined there and the variables do not apply.
- 2.x: `debug agents` shows each agent's resolved rules (last match wins) but not its tools, so the preflight proves that `subagent` (the 2.x name of `task`), `execute`, the web tools, `skill`, `codesearch` and `external_directory` are denied for every resource, `execute` by its last matching rule, and that after the last `*_*` deny no rule allows, asks or partly denies an action that could contain `_`. It also proves that `edit` is denied for an absolute path and for `.`, the worktree itself. It stops with "riggverk-delegate is missing" when the agent did not resolve.
- 2.x: `edit` resources are relative to the session directory inside the worktree and absolute outside it, so `"/*":"deny"` refuses every edit outside the worktree and `".":"deny"` an edit of the worktree directory itself. Both matter for OpenCode's `worktree_remove` tool, which is keyed on `edit` and does not check `external_directory`, so `"*_*"` does not remove it and only these rules stop it from deleting this or another OpenCode-registered worktree. On 1.x `edit` resources are relative paths, never `/…` or `.`, so the two rules do not match there.
- 2.x: OpenCode's portable scanner splits a call into commands like 1.x and matches each command's text, so these rules and the gaps above hold on 2.x too (checked against the 2.3.2 scanner source and the rules the 2.x preflight resolves). Every allowed form passes; a heredoc or `$( )` is scanned, not refused, and denied by the command inside it (such as `cat`), as on 1.x. The scanner refuses outright what it cannot analyse, such as an unterminated quote or `alias x=y`, which never widens the list.
- Custom tools in `~/.config/opencode/tools/` (or `tool/`) on 1.x are not plugins, so neither `--pure` nor `"*_*"` removes them. If the preflight stops with "riggverk-delegate also has: …", add `"<name>":"deny"` for each listed tool and run again. On 2.x tools come from plugins, which the `plugins` filter turns off; the preflight cannot list tools, so a plugin whose ID starts with `opencode.` would stay unseen.
- A refused tool call still exits 0. On 1.x an unknown or unavailable model exits 1 within seconds with the error on stderr; with no login, 2.3.2 answered through OpenCode's free hosted model instead, and `run.err` names the agent and model in a line `> <agent> · <model>`. Judge by the diff.
- Resume: `opencode session list` from the worktree (`opencode session list --standalone` on 2.x) names the session; run the same command with `-s '<session-id>'` and the follow-up brief.

## Antigravity (`agy -p`)

Permission rules only. `--sandbox` is passed, but it covers shell commands at most, does nothing where it cannot start, and was not seen to engage, so do not count on it. Needs `agy` 1.5.24 or later.

Preflight: `agy usage --json >/dev/null 2>&1`, with stdin closed. It starts no conversation and exits 1 when logged out. Never skip it and never run `agy` with another `HOME`: a logged-out `agy` prints a Google sign-in link and waits for the user.

Before the run, write two files:

- `<T>/wt/.agents/agents/delegate-worker.md`, the agent the run uses. Its `tools` list is what turns off subagents, web and MCP tools: with it, a call to `invoke_subagent` is unavailable. Remove the file in Collect before you commit; if the repository tracks an agent of that name, pick another name here and in `--agent`.

  ```markdown
  ---
  name: delegate-worker
  description: Edits files in the workspace and runs the allowed checks. Nothing else.
  tools:
    - view_file
    - list_dir
    - grep_search
    - find_by_name
    - write_to_file
    - replace_file_content
    - multi_replace_file_content
    - run_command
    - command_status
  ---
  You are a delegate. Do exactly what the brief says, inside the workspace only.
  ```

- `<T>/settings.json`, the settings for this run only:

  ```json
  {"agentMode":"accept-edits","toolPermission":"request-review","allowNonWorkspaceAccess":false,"useG1Credits":false,
   "permissions":{"deny":["mcp(*)","read_url(*)","execute_url(*)","command(git push)","command(git add)","command(git commit)","command(git config)","write_file(.agents)","write_file(<check script>)","write_file(package.json)","write_file(.husky)","write_file(.githooks)"],
                  "allow":["command(git status)","command(<check command>)"]}}
  ```

```sh
cd "<T>/wt" && perl -e 'alarm shift; exec @ARGV or die "exec: $!"' 1800 \
  env -u ANTHROPIC_API_KEY -u OPENAI_API_KEY -u CODEX_API_KEY -u GEMINI_API_KEY \
    GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=core.hooksPath GIT_CONFIG_VALUE_0=/dev/null \
  agy --agent delegate-worker --mode accept-edits --sandbox --disable-slash-commands --print-timeout 29m \
    --settings "<T>/settings.json" --output-format json [--model '<model>'] \
    -p "$(cat "<T>/brief.md")" \
    < /dev/null > "<T>/out.json" 2> "<T>/run.err"
```

- Run it from the worktree: there is no `--cwd`, and the launch folder is the workspace. The brief goes in `-p`, since stdin takes no text prompt; a 20 KB brief passed.
- `--mode accept-edits`, never `auto`: its changelog says `auto` writes outside the workspace of a versioned repository without asking. Never `--dangerously-skip-permissions`.
- A command that is not on the allow-list is not skipped: the run ends at once with exit 0, status `SUCCESS` and an empty `response`, and `run.err` says the tool was auto-denied. The same happens for a write outside the worktree. So the brief must name the only commands that exist, exactly as allowed, and say that any other command ends the run. Treat an empty `response` or that line in `run.err` as not finished.
- Allow one exact `command(<command>)` per acceptance check. A longer command that starts with an allowed one was refused when it chained (`&&`, `;`) or redirected, but an option is not: `git diff` is left out because `git diff --output=<file>` wrote outside the worktree. In `deny`, list a `write_file(<path>)` for every file the checks execute and every hook folder, and drop the ones that are the slice's scope. `write_file(.agents)` keeps the delegate from widening its own tool list. Whether these settings replace the user's own `agy` permissions or add to them is not known, so a standing allow there may bring a command back (Standing rules above).
- It cannot be made to skip the user's global rules and skills: they load on every run (about 12,000 input tokens each time), and so do a repository's own `.agents/` hooks, rules and MCP config. Say in the brief that the delegate ignores its rules about delegating, orchestrating and report formats, and paste the conventions that matter.
- The answer is the `response` field of `out.json`; check `status` and the exit status too. Exit 1 is a rejected model or setting, exit 3 a model error or the print timeout (`run.err` carries an `AGY_ERROR:` line), 142 the alarm. `usage` goes in the report; there is no cost field. `conversation_id` resumes the run: the same command with `--conversation '<conversation_id>'` and the follow-up text in `-p`.
- Model families. Antigravity counts Gemini models against one usage limit and Claude and GPT models against another, each with a five-hour and a weekly window. `agy models` lists the ids. Pass a model only as the user's request or rules name it, for example a rules line `Delegate models: agy gemini=<model>, agy claude=<model>`: use the family the user asked for, else the first one in that line. That line names models only; it is not an opt-in to delegate. `agy usage --json` shows what is left without spending anything: read only each bucket's `id`, `remaining_fraction` and `reset_time` (absent while a bucket is untouched) under `command.data.groups`, and say them as a percentage. When a run stops on a usage limit and the user's rules name the other family, say so and run the slice there; otherwise follow Failure modes in SKILL.md.
- Not tried inside Codex's sandbox; expect it to fail there as the Claude Code route does (no network, no login), and request escalated permissions for this command, once per run.

## Other CLIs

Use another agent CLI only when it has a documented non-interactive mode and its `--help` shows how to: start in a given directory, keep writes inside it, refuse network or at least push, turn off its subagents and MCP servers, close stdin, and write the final message to a file. Without all of that, use a subagent or do not delegate.
