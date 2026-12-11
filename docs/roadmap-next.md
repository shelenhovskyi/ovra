# Next tasks

Status: checked 2026-12-10. The queue written on 2026-11-25 (tasks 1 to 8
below) has landed; this page keeps only what is still open from it. New
work comes from the owner through the project's coordinator, one thread
per area (`docs/agents/parallel-work.md`). Larger work in progress has its own
steps:

- One task graph run by a scheduler (ADR 0042): stages in
  `docs/specs/task-graph.md`.
- The core in a background process (ADR 0040): steps in
  `docs/specs/background-core.md`.

Out of scope until the owner says otherwise: releases and code signing
(the updater and release job are built, ADR 0044, and wait for the owner's
keys). The macOS sandbox exists and is off by default
(`docs/specs/sandbox-switch.md`); the Windows sandbox is in progress
(`docs/specs/sandbox-windows.md`).

## Open: panel logic into models

The UI suite's CPU time goes mostly to mounting whole components, and the
two largest are hard to change safely: `ui/src/agents/Transcript.svelte`
(about 1,900 lines) and `ui/src/coordinator/Page.svelte` (about 1,900
lines). Move their logic (what is shown, folded, grouped, answered) into
`*.svelte.ts` models, test it there, and keep two or three component tests
per file for the wiring. One task per file. Transcript: what is shown,
drawn and placed is in `ui/src/agents/transcript-view.svelte.ts`; the
Coordinator page: where what waits and what was decided stand, task lines
under its words and the drawn lines in `ui/src/coordinator/page-view.svelte.ts`.

## Done: the queue of 2026-11-25

1. Orchestration gaps and the 3.E scenario.
2. Claude driver bugs from the live suite (`just agents-live`).
3. Sandbox and netproxy tightening, with attack tests in `tests/security`.
4. Git panel follow-ups (literal pathspecs, hooks, blame errors).
5. Dev server follow-ups (`.ovra/servers.json` from the dialog, refusal
   reasons in the browser pane).
6. Test speed: Rust budget as CPU time, mean time per test
   (`scripts/test-budgets.json`).
7. Specs `docs/specs/worktree-setup.md`, `docs/specs/checkpoints.md` and
   `docs/specs/pr-flow.md`, approved and built.
8. Review by hunk and line comments to agents (`review.discard_hunk`,
   `review.comment`).
