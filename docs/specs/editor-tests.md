# Tests in the editor

Status: approved by the owner 2026-12-09 (item 22 of the ideas list: "a ▶
beside a test runs it with the project's runner, found by itself; a red
result offers Fix, which starts a task with the output. Turned on in
Extras."). In progress.

## Problem

To run the one test under the cursor the person opens the Terminal, recalls
the runner's syntax and types the test's path. To have an agent fix a test
that fails they copy its output into a new task by hand.

## What the person sees

Off until **Settings > Extras > Run tests from the editor** is on.

- A ▶ in the gutter beside each test the editor can see, and one on line 1
  for every test of the file. Tooltip: "Run `<name>`" or "Run the tests
  in this file".
- Pressing it runs the test in a new tab of the terminal drawer under the
  editor, which opens; the tab's title is the command. It runs with the
  person's own rights, as a command they type in the Terminal does (not in
  an agent's sandbox).
- While it runs the ▶ is dimmed. When it ends the mark turns green (passed)
  or red (failed) from the exit code; a run of the whole file marks the
  file's ▶, and each test whose own result the runner printed (cargo test,
  nextest, go test -v). A closed tab or a killed runner clears the mark.
  Any mark still runs again on a press.
- A red test line ends with **Fix**: it starts a task through the
  Coordinator with "Fix the failing test `<name>` in `<file>`." and the
  command and the last 200 lines of its output as a terminal item. Fix goes
  once per failure; a new run brings it back.

Marks live in the window's memory, per file, until it closes.

## Which tests the editor sees

Found with the tree-sitter grammars Ovra already loads, by a `tests.scm`
query per language beside its `highlights.scm`, in the highlight worker:

| language                             | a test                                                                  | scopes (they name it) |
| ------------------------------------ | ----------------------------------------------------------------------- | --------------------- |
| Rust                                 | a `fn` with an attribute `#[test]` or `#[<path>::test]` (`tokio::test`) | `mod`                 |
| JavaScript, TypeScript               | `test(`, `it(` (with `.only`, `.skip`, ...) and a string name           | `describe(`           |
| Python, in `test_*.py` / `*_test.py` | `def test…`                                                             | `class Test…`         |
| Go, in `*_test.go`                   | `func TestX(`                                                           | none                  |
| Swift                                | `func test…` in a class                                                 | the class             |

## The runner

Found from the files above the test's file, the nearest first, read with
`fs.read_file`; a file with no runner shows no ▶.

| project file                    | runs (in that file's folder)                                        |
| ------------------------------- | ------------------------------------------------------------------- |
| `Cargo.toml` with a `[package]` | `cargo test -p <name> [--test <stem>] <mod::path::name> -- --exact` |
| `package.json` naming `vitest`  | `npx vitest run <file> -t <^names$>`                                |
| `package.json` naming `jest`    | `npx jest <file> -t <^names$>`                                      |
| `go.mod`                        | `go test ./<dir> -run ^TestX$`                                      |
| `Package.swift`                 | `swift test --filter <Target>.<Class>/<name>`                       |
| a Python file (pytest)          | `python3 -m pytest <file>::<Class>::<name>` from the project root   |

- `cargo nextest run` instead of `cargo test` when the project shows it uses
  nextest: a `.config/nextest.toml`, or `nextest` in `.ovra/check.json`'s
  command or in the justfile's `test` recipe. (Ovra cannot see what is
  installed without asking the computer; a project that uses nextest has it.)
- A whole-file run leaves the test's own filter out (Rust: the module path,
  Go and Swift: all the file's tests). Wrappers such as `just test` or
  `.ovra/check.json` run the whole project, so they are not used for one
  test or file.
- The command is a program and its words, no shell: a test's name never
  becomes shell syntax.

## How it works

- `terminals.open` takes `run`: the program and its arguments, run in `cwd`
  instead of the shell (`TerminalService::open_command`, as extension
  commands run); the terminal ends when it does and `terminals.exited`
  carries the code. It gives no more reach than the shell the same request
  opens, and stays refused for the phone as every `terminals.*` request is.
- The UI shows that terminal (`showTerminal`), keeps the run by terminal id,
  and on `terminals.exited` reads `terminals.scrollback` for the per-test
  results and Fix's output.

## Not now

- Whole-project runs, debugging a test, coverage.
- Per-test results of Vitest, Jest, pytest and Swift from their reporters.
- Swift Testing's `@Test`, parameterised tests (`test.each`), Rust tests
  made by macros.
