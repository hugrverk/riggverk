---
name: diagnose
description: Use when tracking down a bug, flaky failure, stale state, regression or slowdown. Reproduce the symptom and isolate the cause before proposing a fix.
license: MIT
metadata:
  category: diagnosis
  risk: medium
  targets: codex, opencode, claude, cursor, copilot, pi, kilo, antigravity, grok
  related: tdd
  source: https://github.com/mattpocock/skills (diagnosing-bugs, MIT)
---

# Diagnose

No blind fixes. Build a feedback loop first, then use it to falsify hypotheses.

Done when: the root cause is stated, the original feedback loop was re-run after the fix (or the gap is stated), and all temporary instrumentation is removed.

## Redact

Commands, outputs, logs, and captured artifacts you show must carry no secrets. Replace any token, password, cookie, or auth header with `<REDACTED>`, drive loops from environment variables so credentials stay out of what you quote, and quote only the lines that carry the signal. If redacted output is not enough to diagnose, say so and ask.

## Process

1. **Understand the report.**
   - Restate the observed symptom and expected behavior.
   - Identify the smallest user-visible behavior that proves the bug.
   - Read relevant code and local docs before changing anything.

2. **Build a feedback loop.** This is the skill; everything else consumes it.
   - Prefer the fastest deterministic signal that reaches the bug: failing test, CLI command, HTTP script, browser check, fixture replay, trace replay, or small harness.
   - The loop is ready when you can name one command that you have already run once (show the invocation and its redacted output) and that is:
     - red-capable: it drives the real code path and asserts the user's exact symptom, not "runs without erroring";
     - deterministic: same verdict every run;
     - fast: seconds, not minutes;
     - agent-runnable: no human in the loop.
   - If flaky, raise the reproduction rate with repeats, stress, fixed seeds, controlled time, or a narrower setup until it is debuggable.
   - If no loop is possible, stop and report what was tried plus the artifact needed from the user. Do not hypothesise without a loop.

3. **Reproduce and minimise.**
   - Run the loop until the failure is observed and matches the user's symptom, not a nearby one.
   - Cut inputs, setup, and code path one at a time, re-running after each cut, until every remaining element is load-bearing.
   - For asynchronous failures, vary start order as well as completion order. Check whether an obsolete caller can supersede current work before its first await. Cover both success and failure.
   - Keep the original full-path repro for final verification.
   - For regressions, find the last known-good commit or version. Bisect only with a scriptable loop, in a clean temporary worktree, and only after the user approves it; `git bisect` moves HEAD and must not run in the user's working tree.

4. **Hypothesise.**
   - List 3-5 ranked, falsifiable hypotheses and show the list before testing any; the user may re-rank it. Do not block on a reply.
   - Format each as: "If X is the cause, then Y should happen when Z changes."
   - Test one hypothesis at a time. If three are falsified without narrowing the cause, return to minimise or zoom out instead of guessing on.

5. **Instrument.**
   - Use debugger or REPL inspection when available.
   - Otherwise add targeted logs at decision points that distinguish hypotheses.
   - Tag temporary logs with a unique prefix like `[DEBUG-a4f2]`.
   - For performance bugs, measure first: baseline timing, profiler, query plan, or benchmark.

6. **Fix.**
   - If a test seam already exists at the call site, turn the minimised repro into a failing test first, watch it fail, apply the smallest fix, then watch it pass.
   - If no such seam or test setup exists, do not build test infrastructure unprompted: fix, verify with the original loop, and record the missing seam as a gap.

7. **Verify and clean up.**
   - Re-run the minimised signal and the original feedback loop.
   - Remove all tagged debug logs and throwaway harnesses.
   - State the root cause, fix, commands run, and any unverified risk. When a commit or PR is requested, name the confirmed hypothesis in its message.

## Guardrails

- Do not patch based on vibes.
- Do not propose fixes before the root cause has been investigated and stated.
- Do not broaden scope into unrelated refactors.
- Do not keep temporary instrumentation unless it becomes intentional observability.
- Do not claim the bug is fixed unless the original loop was rerun or the gap is stated.
