# Notices

Some bundled Riggverk skills are adapted from skill work by Matt Pocock (https://github.com/mattpocock/skills).

Original author:
Matt Pocock

Adaptations:
Hugrverk

Adapted material and bundled skills it informs:

- `diagnosing-bugs` informs `diagnose` (redaction, feedback-loop acceptance criteria, the minimize step, ranked falsifiable "if X is the cause" hypotheses, tagged debug logs, regression tests at a seam).
- `tdd` informs `tdd` (seams, tautological-test anti-pattern, mocking at system boundaries).
- `prototype` informs `prototype` (pure logic module, `?variant=` UI hosting, state surfacing, stating the assumed branch).
- `handoff` informs `handoff` (redaction, OS temporary directory, referencing rather than duplicating, suggested skills).
- `writing-for-agents` informs `context-budget` (no-op test, sediment, single source of truth, pointer wording).
- `grill-me` and `grilling` at commit `4ae2317ddb22b046e26455e4f9c9b3aaaf62212d` inform `grill-me` (rounds over the decision frontier, a recommendation per question, facts versus decisions, and prototypes for questions that need something to react to).
- `retro` informs `retro` (its improvement categories and the implementation-versus-review split).

The text of these skills was paraphrased and restructured for Riggverk; the ideas and structure credited above come from the original work.

License of the original work:

MIT License

Copyright (c) 2026 Matt Pocock

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The root LICENSE applies to this repository. This notice preserves attribution for adapted third-party skill material included in the bundled starter workspace.

## crucible red-team skill

The fresh-critic loop of `adversarial-implementation` and `adversarial-review` draws on the `red-team` skill of [raddue/crucible](https://github.com/raddue/crucible) (`skills/red-team/SKILL.md` and `red-team-prompt.md`, read at commit `3b871d38f216e0dfcb7826fd09b979f3b85dce98`). Used: a fresh critic each round, the steel-man finding format (**Best Defense** and **Why The Defense Fails**), the Fatal, Significant and Minor severities with Minor never blocking, and iterating until the work is clean or the weighted score (Fatal 3, Significant 1) stagnates. The text was reworded and extended for Riggverk; the proof rule, the minimality dimension, frozen tests and the deletion-only round are Riggverk's own.

License of the original work:

MIT License

Copyright (c) 2026 raddue

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## dementev-dev adversarial-review

`adversarial-implementation` and `adversarial-review` also draw on [dementev-dev/adversarial-review](https://github.com/dementev-dev/adversarial-review) (`SKILL.md`, read at commit `584ae8d1c62c75bedfdc191a0a8393c3bbf819fe`), licensed under the [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0). Used: the read-only critic as "an auditor, not a contributor", the aim to break confidence in the change, and the lead's accept, re-scope or reject adjudication of each finding. Changes: the ideas were reworded for Riggverk, any critic harness was allowed, and rejections were tied to proof (a failing test or command, or a quoted requirement). No files of that work are included.

## superpowers writing-plans

The "Avoid placeholders" step of `implementation-plan` (no placeholder markers, no generic test or error-handling chores, no "similar to the previous task") is adapted from the "No Placeholders" list of `skills/writing-plans/SKILL.md` in [obra/superpowers](https://github.com/obra/superpowers) at commit `5bf4e78011075bcfc0dc295f0724994cd123ee71`. The wording is Riggverk's.

License of the original work:

MIT License

Copyright (c) 2025 Jesse Vincent

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## superpowers dispatching-parallel-agents and using-git-worktrees

`delegate` draws on two skills of [obra/superpowers](https://github.com/obra/superpowers) at commit `2ce8aa15d05bd57213e6f746f953aafb7ded7a8b`: from `skills/dispatching-parallel-agents/SKILL.md`, one agent per independent slice with no shared files or state, a focused, self-contained brief with explicit constraints and expected output, and checking the returned work for conflicts before running the full suite; from `skills/using-git-worktrees/SKILL.md`, preferring the harness's native worktree tool over `git worktree add`, and a clean baseline run in the new worktree before work starts. The wording is Riggverk's; the CLI recipes, write confinement and the PR-style review are Riggverk's own. Same MIT license and copyright as in the superpowers writing-plans entry above.

## superpowers receiving-code-review

`review-response` adapts the method of `skills/receiving-code-review/SKILL.md` in [obra/superpowers](https://github.com/obra/superpowers) at commit `2ce8aa15d05bd57213e6f746f953aafb7ded7a8b`. Used: verify each point against the codebase before implementing it, no performative agreement or gratitude in replies, clarify unclear items before implementing related ones, the "is it actually used" check before building requested scope, fixing blocking issues first, pushing back with technical evidence, a one-line correction when pushback was wrong, and replying inside the review thread. The wording is Riggverk's; the fix, push back and ask verdicts, one commit per theme, and approval before posting are Riggverk's own. Same MIT license and copyright as in the superpowers writing-plans entry above.

## openai/skills gh-address-comments

`review-response` also draws on the `gh-address-comments` skill of [openai/skills](https://github.com/openai/skills) (`skills/.curated/gh-address-comments/SKILL.md`, read at commit `49f948faa9258a0c61caceaf225e179651397431`), licensed under the [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0). Used: finding the open PR of the current branch with gh, numbering every review thread and comment with a short summary of the fix it needs, and letting the user choose which items to address before changing code. Changes: the text is Riggverk's own, threads are read with the GitHub GraphQL API instead of a bundled script, and each item is verified and sorted before the user chooses. No files of that work are included.

## Cloudflare security-audit-skill

The bundled `security-audit` skill is vendored from [cloudflare/security-audit-skill](https://github.com/cloudflare/security-audit-skill) at commit `c1c8a8c1471069fb0e188eeaff69b8e8db6564a8`, as recorded in [UPSTREAM.md](resources/default-workspace/skills/security-audit/UPSTREAM.md).

Path: `resources/default-workspace/skills/security-audit/`. Copyright (c) 2025-2026 Cloudflare, Inc. Licensed under MIT; the full [license](resources/default-workspace/skills/security-audit/LICENSE) accompanies the vendored files. Local adaptations are described in `UPSTREAM.md`.

## openai/skills gh-fix-ci

`ci-triage` draws on the `gh-fix-ci` skill of [openai/skills](https://github.com/openai/skills) (`skills/.curated/gh-fix-ci/SKILL.md`, read at commit `49f948faa9258a0c61caceaf225e179651397431`), licensed under the [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0). Used: checking gh authentication first, finding failed checks with `gh pr checks --json`, reporting a check that is not a GitHub Actions run by its link only, and reading a job's own log when the run is still in progress. Changes: the text is Riggverk's own; the failure classes, the local reproduction, the hand-off to `diagnose`, the redaction rules and the approval-gated rerun are not in that work. No files of that work are included.

## t3dotgg/tstack

`pr-workflow`, `review-response` and `pr-modernize` draw on [t3dotgg/tstack](https://github.com/t3dotgg/tstack) at commit `1085050f3baed1ac724caa4a8166145fb2ac88af`.

- From `skills/file-pr/SKILL.md`: a PR description that leads with the problem, a title that states the effect, and a REST fallback for an exhausted GraphQL limit.
- From `skills/babysit-pr/SKILL.md`: one watcher per PR, checking the GraphQL rate limit, readiness conditions on the latest head, reporting `BEHIND` and `DIRTY`, declining findings that grow a PR, and preferring the fix that leaves less code.
- From `skills/leaving-pr-comments/SKILL.md`: confirming the posted comment's URL.
- From `skills/modernize/SKILL.md`: stating the smallest goal first, the modernize, rework or close disposition before pushing, judging what changed around a PR rather than only its conflicts, a disposable worktree, comparing with `git range-diff`, and a lease tied to the observed head.
- From `skills/takeover/SKILL.md`: importing the original commits, preserving contributors' credit, treating a handoff as context rather than proof, confirming the original failure, and rechecking the source PR.

The text was rewritten for Riggverk. Riggverk's own part is the reading of check results, the handling of a PR with no checks, the verdicts, an explicit ok for each force push, push, comment and post, the guards against running a PR's hooks and shell syntax, the cleanup, and the hand-offs to `ci-triage` and `review-response`. No files of that work are included.

License of the original work:

MIT License

Copyright (c) 2026 Theo Browne

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## emilkowalski/skills emil-design-eng

`motion.md` in `frontend-design` draws on the `emil-design-eng` skill of [emilkowalski/skills](https://github.com/emilkowalski/skills) (`skills/emil-design-eng/SKILL.md`, read at commit `64eb3deb9a5fbfa041faf783e0bc3fd635872e9c`). Used: deciding in order whether to animate, why, with which easing and for how long; leaving frequent and keyboard-driven actions unanimated; ease-out for enter and exit and no ease-in on UI; short durations per kind of element with an exit faster than the enter; never animating from `scale(0)`; popovers that grow from their trigger while dialogs stay centered; a slight scale on press; instant neighboring tooltips; transitions rather than keyframes where motion can be interrupted; velocity-based dismissal; animating only `transform` and `opacity`; gating hover motion on a fine pointer; and keeping opacity changes under reduced motion. Changes: the text is Riggverk's own and shorter, without code examples, library-specific advice, the persona, the fixed opening reply or the required review table; the values are defaults that a product's own motion tokens override. No files of that work are included.

License of the original work:

MIT License

Copyright (c) 2026 Emil Kowalski

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## pbakaus/impeccable

`frontend-design` and `screenshot-review` also draw on [pbakaus/impeccable](https://github.com/pbakaus/impeccable) (`plugin/skills/impeccable/SKILL.md`, `skill/reference/craft-floor.md` and `skill/reference/typeset.md`, read at commit `b49177d32788f2dc585c42831d845dacf1ebed2c`), licensed under the [Apache License, Version 2.0](https://www.apache.org/licenses/LICENSE-2.0). Used: concrete signs of generic AI-made design (gradient text, same-size icon cards as the page structure, the big-number hero, decorative glass, a stripe down one side of a rounded box, glyphs or emoji as icons), styling the browser surfaces a page does not draw (selection, focus ring, scrollbars, tabular numerals), and a body measure of about 65–75 characters. Changes: the ideas were reworded for Riggverk as signs to avoid unless the product already uses them, under the existing rule that a mature design system is preserved; the launcher, hooks, detector, modes and commands of that work are not used. No files of that work are included.

## robonuggets/be-ambitious

`raise-the-bar` draws on the `be-ambitious` skill of [robonuggets/be-ambitious](https://github.com/robonuggets/be-ambitious) (`SKILL.md`, read at commit `dc116a3ebd8cf772e4d0930626f67369bd60399d`), which turns Felix Rieseberg's article [How to be more ambitious: a tutorial for humans with models](https://felixrieseberg.com/how-to-be-more-ambitious-a-tutorial-for-humans-with-models/) (13 October 2026) into agent steps; the ideas are the article's. Used: aiming at the outcome a task serves (Altitude), working from the rawest material with a practitioner's methods and a check outside the agent and the user (Depth), bringing in another discipline's method rather than its voice (Range), and "better, not bigger". The text is Riggverk's own paraphrase: the Depth lever follows the order of the article's questions, and apart from the phrase "better, not bigger" it quotes neither work. Riggverk's own part is the explicit-only invocation, stopping after the proposal for the user to pick, keeping the task as asked as the first option, leaving a narrow fix narrow, the ask-first marking of wider steps, and building the chosen option as the smallest safe diff. No files of that work are included.

License of the original work:

MIT License

Copyright (c) 2026 RoboNuggets

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

## Acknowledgements

These skills share an idea with public work but no text, structure or distinctive method taken from it:

- `zoom-out` takes its name and idea (go up a layer and map the modules and callers before editing) from the former `zoom-out` skill in [mattpocock/skills](https://github.com/mattpocock/skills) (MIT, removed upstream); its text is Riggverk's own.
- `frontend-design` shares the framing of committing to one coherent aesthetic direction, and matching implementation complexity to it, with the late-2025 `frontend-design` skill in [anthropics/skills](https://github.com/anthropics/skills) (Apache-2.0); its text and structure are Riggverk's own.

Bundled skills credit their upstream in `metadata.source` of their `SKILL.md`, and carry `license: MIT` (the root LICENSE).

## Lobe Icons

The vector paths of the agent icons in `src/ui/agentIcons.tsx` (Claude, Codex, Cursor, GitHub Copilot, OpenCode, Pi, Kilo Code, Google Antigravity and Grok) come from [Lobe Icons](https://github.com/lobehub/lobe-icons) (`@lobehub/icons-static-svg` 1.101.0), (c) LobeHub, licensed under the MIT License. The marks themselves belong to their owners and are used only to name the tool each icon stands for; Riggverk is not affiliated with or endorsed by them.
