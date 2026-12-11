# Flaky tests

A test that sometimes fails on the same code is a bug, in the test or in
Ovra. Find the cause and fix it. Never skip, ignore, quarantine or loosen a
test to make CI green, and never add a sleep or a longer timeout to hide a
race.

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
