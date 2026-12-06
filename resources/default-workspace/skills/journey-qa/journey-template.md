# Journey template

Two parts: the spec (what to walk, kept in the repository as `docs/journeys/<area>.md` or given in the chat) and the report (what happened, kept outside the repository with the screenshots).

## Spec

```markdown
# <App or area> journeys

App: <how to start it, the build or URL>
Isolation: <throwaway home, data folder, browser profile, test accounts>

## J1 <the user's goal, in their words>

Preconditions: <state and test data before step 1>

1. <action> → <expected result the user would see>
2. <action> → <expected result>

Done when: <the state that proves the goal was reached>
```

Write steps as a user would do them, and expected results as something visible or checkable: text on screen, a file on disk, a command's output.

## Report

```markdown
# Journey run <date>

Spec: <path or "chat">
Build: <version, commit>   Machine: <OS>   Driver: <tool>
Isolation: <what was isolated, and how>
Judge: <none, or the independent judge's result>

| Story | Verdict | Steps passed | Note |
|---|---|---|---|
| J1 <goal> | pass / fail / blocked | 4 of 4 | |

## J1 <goal>

| # | Action | Expected | Check | Result | Screenshot |
|---|---|---|---|---|---|
| 1 | <action> | <expected> | dom / vision / state: <what was read> | pass / fail / unverified | J1/01-<slug>.png |

Failures: <what happened instead, and the steps to reproduce it>

## Not run

<stories or steps not run, and why>

## Cleanup

<apps, servers, simulators started and stopped; temp folders left>
```
