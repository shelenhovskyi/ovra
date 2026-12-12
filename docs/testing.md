# Testing

Read this before you add or change a test, and when a test fails or runs
slow. `CLAUDE.md` holds the short form of these rules.

## What a test must be

Every behaviour change comes with a test (`CLAUDE.md`), and every test must
earn its place:

- It fails when the fix or feature is reverted. Revert once and watch it
  fail before you land it.
- Its expectations are written out in the test. Never compute the expected
  value with the production code under test.
- It runs the real code. Fakes stand in only at the edges Ovra does not
  own (the OS, agents, the network, the clock), and a test never asserts
  only that a fake was called.
- It goes through the module's own seams, never into private state, and
  production code gets no item made public or exported only for a test.
- It does not pin copy, constants or how many entries a list has. Word
  budgets (`tests/e2e/specs/words.spec.ts`) are the one exception: the count
  is their point.
- One invariant beats many examples: no tables that try every combination
  (`it.each` over a cross product); state the rule once, in a property test
  (`props.rs`) when the input is open-ended.
- It never waits on the wall clock (see "Test speed").
- A low-value test you touch (one that breaks the rules above) is rewritten
  to meet them or deleted, not updated as it is.

Test logic at the lowest level that can catch the bug: unit tests first,
integration tests for crate seams, e2e only for user-visible flows.

## Journeys

Eight e2e tests walk the flows a person cannot do without: connect and
open a folder, give a task, answer it, keep its result, edit a file and
commit. They are tagged `@journey` and run with every other test; `just
e2e-journeys` runs only them (about half a minute) for a quick look after
a wide change. A failing journey is the first thing to fix. The list below
and the tags must agree (`scripts/check_docs.py`); add a journey only for a
flow a new person meets on their first day, and keep the list short.

- `tests/e2e/specs/shell.spec.ts`: "UI connects to the headless core, shows the first run and refuses a wrong token"
- `tests/e2e/specs/shell.spec.ts`: "Choose folder shows the folder browser in a browser tab, which opens the chosen folder on the Coordinator"
- `tests/e2e/specs/tasks.spec.ts`: "a task in your folder is answered from the keyboard, and its steps fold once the turn ends"
- `tests/e2e/specs/tasks.spec.ts`: "a Coordinator task's parts wait in Needs you, and Next walks the person through their requests"
- `tests/e2e/specs/deferred-questions.spec.ts`: "an agent's questions wait on the Coordinator page under a footnote, and an option answers each at once"
- `tests/e2e/specs/review.spec.ts`: "a task's parts are kept with Undo after the Keep, and sent back for changes"
- `tests/e2e/specs/editor.spec.ts`: "edit a file with highlighting and save it to disk"
- `tests/e2e/specs/git.spec.ts`: "stage a file and one hunk, commit, and switch to a new branch"

## Test speed

The suite must stay fast; slow tests are bugs.

- Budgets are in `scripts/test-budgets.json`: a mean time per test for each
  suite (so adding tests needs no raise, slower tests fail) and a limit per
  test (run time, compilation excluded; Rust and UI count CPU time, so other
  agents' load on the machine does not fail them; e2e counts wall time on
  one Playwright worker, so tests do not slow each other down). `just test`
  fails on the Rust budget; `just ui-budget` and `just e2e-budget` fail on
  theirs. `just test` (UI) and `just e2e` only warn, as one run's sum
  depends on the machine. Each prints the five slowest tests. Raising a
  budget needs a human.
- Hard limits: Rust tests are killed after 3 s (`.config/nextest.toml`),
  Vitest after 1 s, Playwright after 10 s (15 s in WebKit, ~1.6x slower).
- No `sleep` or fixed waits: use fake clocks (`tokio::time::pause`,
  `vi.useFakeTimers`) and wait on conditions.
- Use fakes instead of real processes, network or agents. Share expensive
  setup (one daemon per e2e run, not per test).
- When you add tests, check the printed slowest list; if your tests are on
  it, make them faster before pushing.

## Performance contracts

A speed the person feels (opening a file, switching a task) is kept by a
contract: a test that counts the work done (chunks loaded, requests,
renders) rather than timing it, so it holds on any machine. Contracts live
in `tests/e2e/specs/perf-contracts.spec.ts`, each titled `contract: ...`
with the work it counts, and each also shows that its check sees the work
when it is due (a Markdown file without a mermaid block loads no Mermaid;
one with a block does). Add one when a change makes something fast that a
later change could quietly make slow again.

## Soak

`just soak` starts three rounds of eight tasks with the fake agent in one
git project, with the window open, then measures what a long day leaves:
core memory per finished session and its growth per round (a leak), and
at rest the frames the window asks for, its page changes per second and
the core's CPU. Targets are the `soak.*` lines of
`tests/perf/targets.json`. It is outside the gate and CI; run it after a
change to how sessions start, end or show in the list. Its first run found
copies made at once failing in git (fixed in `crates/worktree`).

## Flaky tests

A test that sometimes fails on the same code is a bug, in the test or in
Ovra. Find the cause and fix it. Never skip, ignore, quarantine or loosen a
test to make CI green, and never add a sleep or a longer timeout to hide a
race. `just check` fails on `.only(`, `.fixme(`, a `.skip(` without a
condition, and a Rust `#[ignore]` whose reason does not say where the test
does run (a `just` recipe, a CI job, `--ignored` by hand, or a helper
process): `scripts/check_test_marks.py`.

A Rust test waits through `ovra_services::fakes::wait` (in `ovra-core`
tests, `crate::fakes::wait`), never by a count of scheduler turns: `until`
(and `until_some`, `until_async`, `until_blocking`) looks at the condition
and fails after 2 s of real time naming it, so a loaded machine only makes
it slower. A check that something does NOT happen uses `settle` or `stays`,
which give every ready task 100 turns first; wait for work in another
thread or process to end before settling. `just check` fails on any other
`yield_now` (`scripts/check_test_waits.py`).

Timing-dependent e2e checks (scrolling while text streams in, a view that
follows its end) are tagged `@extra` instead (owner, 2026-12-08): they run
only on demand, `just e2e-extra`, when their behaviour changes, and in CI
without failing the build. A new test of that kind gets the tag; everything
else stays required.

## WebKit

The macOS app draws its window with WebKit, every other e2e run uses
Chromium. `just e2e-webkit` runs the same specs in Playwright's WebKit, and
CI runs it on each batch of pushes, so a WebKit bug (scrolling without scroll
anchoring, selection, the clipboard, a load cancelled by a reload) starts as a
failing test. A spec that must differ by engine reads Playwright's
`browserName` and says why next to it. `just gate` runs Chromium only.

## Property tests and fuzzing

Code that reads text an agent or a project controls (Full access's
command checks, rule globs, project paths, the proxy's hosts and URLs)
also has property tests (`proptest`, files named `props.rs` beside the
module's `tests.rs`): generated input, with the invariant stated once
(an asking command wrapped in `sudo` or `sh -c` still asks; a parsed path
stays under the root). They run in `just test` at 256 cases each, a few
tens of milliseconds; `PROPTEST_CASES=20000 just test` searches longer.
A case they find becomes a plain example test as well.

Fuzz targets in `fuzz/` (cargo-fuzz, nightly Rust) feed the same checks
arbitrary bytes and catch panics and hangs: `just fuzz <target>
[seconds]`. They are outside `just gate`, `just test` and the budgets;
the nightly workflow (`.github/workflows/nightly.yml`) runs each for five
minutes. A crash or hang is saved in `fuzz/artifacts/`; fix it with a
regression test.

## The live suite every night

`.github/workflows/nightly.yml` also runs the live suite
(`tests/agents/README.md`) against the newest Claude Code, once per
version, with the `OVRA_TEST_API_KEY` secret. It fails when Ovra no
longer works with that version, and compares the shape of the sessions
it records with `crates/agent-runtime/fixtures` (`tests/agents/shape.ts`).
Both are reported in the issue labelled `live-claude`, which keeps the
last version checked and the last that passed.

## Which tests run before a push

`just gate` (`scripts/gate.py`) runs only what a change can reach: clippy
on the changed crates and the crates that depend on them, a Windows build
of the same crates with their tests (`cargo check --target
x86_64-pc-windows-gnu`, warnings as errors, as CI builds; cloud sessions
install the target and mingw-w64 at start), the Rust tests of
the changed crates, the Vitest files that import a changed file, and the
e2e specs `tests/e2e/areas.json` maps to the changed areas. Specs tagged
`@look` (layout, widths, overlap) run only when the change touches how the
UI looks (CSS, a `<style>` block, class names, `ui/src/kit`). After a rebase
that leaves the change's patch the same, it runs nothing. The whole suite and
the time budgets run in CI on each batch of pushes to `dev`; `main` moves
only to a `dev` commit that passed them (`just ship`, `scripts/ship.py`). When
CI on `dev` is red, the commits since its last green run are the suspects:
`just gate --base <last green sha>` on each finds the one to fix or revert. A
new spec or UI folder
gets a line in `areas.json` (a unit test checks every folder is mapped).

## How CI shows them

- Rust: CI runs nextest with the `ci` profile (`.config/nextest.toml`,
  `NEXTEST_PROFILE=ci`), which tries a failed test once more. A test that
  passed only on its second try is marked `FLAKY` in the run's summary and
  as `flakyFailure` in `junit.xml`. The run stays green, so the rest of
  the suite still reports, but the flaky test still has to be fixed.
- Locally `just test` uses the default profile: a failure is a failure.

## Finding the cause

1. Read the failure in the CI log: the assertion's values usually name
   the race (a millisecond apart, one row more, two events swapped).
2. Run the one test many times. A flake that shows once in a few hundred
   runs often shows under load: run several copies at once, for example
   `seq 800 | xargs -P 16 -I{} <test binary> <test name> -q`.
3. Count failures before and after the fix on the same machine.

## Causes found so far

- **Two clocks.** The core read the wall clock, and so did the test, a
  moment apart. Under `tokio::time::pause` only tokio's clock stands
  still. Check a wall-clock value against the span the test read before
  and after, or give the code a clock the test controls.
- **Order across spawned tasks.** Work handed to `spawn_blocking` or
  `tokio::spawn` one item at a time can finish out of order. Code that
  must keep order (events for extensions) keeps it itself.
- **The OS adds output.** A pseudo-terminal echoes what is written into
  it, even the newline and end-of-file portable-pty writes when its writer
  is dropped. A terminal's input stays open until the terminal is closed.
- **UI state read after its owner went away.** Svelte's `derived_inert`
  warning fails e2e tests (`tests/e2e/test.ts`): a callback ran after the
  component that owned its derived was destroyed.
- **An answer that comes after the screen moved on.** A Keep ends a
  second after its press; by then the person may look at another task.
  What a decision does when it ends names the task it was made on
  (`LookQueue.next(decided)`), never "whatever is on screen now".
- **Look, then act, with another writer between.** Ovra closed a part as
  "already in the project" from a look taken before the person's Undo of
  a Keep, and put the file back. Keep, Replace and their Undo write a
  project's folder one at a time (`review::Claim`), and Ovra's own close
  looks again under that claim.
- **A module mock in the shared Vitest project.** `vi.mock` replaces a
  module only for files that run before anything loads the real one; in
  the shared project (one set of modules) a file passed alone and failed
  in the gate's set. Files that call `vi.mock` are in `ISOLATED`
  (`ui/vite.config.ts`); `scripts/check_vi_mock.py` checks it.
- **An intent that comes before what it acts on.** A double-click's "keep
  this tab" reached the tabs before the click's open did and was lost.
  An ask that may come early is remembered and taken by what it waits for
  (`tabs.keep`), never dropped.
- **A change reported while a listing is on its way.** The file tree
  dropped `fs.changed` (and `fs.git_changed`) for a folder whose first
  listing had not answered yet, though the core may have read the folder
  before the change; under load the new file never showed. A cache that
  loads by request counts a change for a key it is loading as for a key it
  holds, and takes only the newest answer (`TreeModel.fetch`); the tree's
  tests run each way a folder is listed against a change in between.
