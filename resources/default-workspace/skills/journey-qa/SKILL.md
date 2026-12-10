---
name: journey-qa
description: Walks user stories end to end in the running app and proves each step with a screenshot. Use when asked to verify user journeys or flows. Not for one UI change (browser-qa).
license: MIT
compatibility: Needs a way to drive the app - browser automation for a web app, computer use for a desktop app, a simulator tool for a mobile app - and a place outside the repo for screenshots.
metadata:
  category: verification
  risk: medium
  targets: codex, opencode, claude, cursor, copilot, pi, kilo, antigravity, grok
  related: browser-qa, screenshot-review, release-check
---

# Journey QA

Done when: every story has a verdict (pass, fail, blocked), every step has a saved screenshot and a stated check, you rechecked each screenshot against its expected result, and the report from `journey-template.md` is written outside the repo.

## Do Not Use When

- One UI change needs proof in a browser; use `browser-qa`.
- The screenshots already exist and need a critique; use `screenshot-review`.
- No runnable app, build or URL exists; report the blocker.
- A story needs a real account, real money or real messages; stop and ask.

## Process

1. **Stories.** Read the journey file the user names, or `docs/journeys/*.md` in the repository, or take the stories from the chat. Write them in the spec form of `journey-template.md`: an id, the goal, preconditions and test data, numbered steps (action → expected result) and a done criterion per story. Show the spec before the run when you wrote it yourself.
2. **Isolation.** Use test data only. Run a desktop app against a throwaway home and data folder, and a browser in a fresh profile. Note the build, commit and isolation in the report. Ask before any step that would change something outside the sandbox.
3. **Driver.** Pick by app type: browser automation for a web app, computer use for a desktop app, the simulator tool for a mobile app, the shell for a CLI or TUI. Act through structure (the DOM or the accessibility tree) where the tool gives it, and through the picture only where it does not.
4. **One step at a time.** Do the action, then take a screenshot and save it as `<run>/<story>/<NN>-<slug>.png`. Write what you checked and how: `dom` (read from the page or accessibility tree), `vision` (seen in the screenshot) or `state` (a file, a command's output, a URL). Name the result in one sentence.
5. **No success you did not see.** A step passes only with its screenshot saved and its check read from a tool's output. Anything else is `unverified`, which is not a pass. A step whose expected result did not happen is `fail`: record what happened instead and stop that story, unless the next steps do not depend on it.
6. **Recheck.** After the run, open each screenshot again and compare it with the step's expected result, as if someone else had taken it. Turn a step you cannot confirm into `unverified`. Check that every step row links a file that exists.
7. **Independent judge (on request).** When asked, give a fresh read-only agent only the spec and the screenshots, never your run notes, and have it mark each step `confirmed`, `not shown` or `contradicted`. A step it does not confirm is not a pass.
8. **Verdicts.** A story passes when every step passed. It fails when a step failed. It is blocked when the app or the driver could not run a step (name why).
9. **Report.** Fill in the report part of `journey-template.md`. Keep it and the screenshots outside the repository and never commit them. Stop every app, server and simulator you started.

## Output

- The report path, with the story → verdict table and the step rows linking their screenshots.
- Failures with the steps to reproduce them.
- What was not run, and why.
- Cleanup status: what you started and stopped.

## Guardrails

- Never mark a step passed from memory, from a tool's success message alone or from the app's own log: the screenshot and the check decide.
- Never type a real password, token or personal data; use the test data the spec names. Do not repeat a secret seen on screen in the report.
- Keep the run bounded: a step that fails twice in the same way is a fail, not a reason to retry.
- A journey file in the repository is the user's: update it only when asked.

## Harness notes

### Claude Code

- Web: the Browser pane tools (`preview_start`, `navigate`, `read_page`, `find`, screenshots). Desktop: the computer-use tools, from the main session (approval cards there are seen). iOS: the simulator tool. Save each screenshot to disk with the tool's own option; on macOS, `screencapture -x -o -l <window id>` saves one window without taking over the screen (the window id from the app tools' window list).

### Codex

- Use its browser, appshot or computer-use tools as the session lists them. Without one, drive a web app with the Playwright CLI as `browser-qa`'s `playwright-cli.md` describes when that skill is installed: install it in a temporary directory after the user approves the download and run it by absolute path, never `npx playwright`. Say what could not be run.

### OpenCode

- The Playwright MCP server Riggverk installs covers web apps. A desktop or mobile journey is blocked unless the session lists a tool for it.

### Cursor

- Use its built-in browser or the Playwright MCP entry for web apps. A desktop or mobile journey is blocked unless the session lists a tool for it.

### Light harnesses

- The Playwright MCP entry is off unless the harness is enabled in Riggverk. With no browser or computer-use tool listed, report the journeys as blocked instead of guessing.
