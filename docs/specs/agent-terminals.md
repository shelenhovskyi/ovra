# Terminals agents type into

Status: accepted 2026-12-06. The owner took item 4 of the agent tools page
(https://claude.ai/artifact/7rvBEDXnWXNK6VpxdJuqag) with the rest of the
list. Item 19 (Flutter and React Native reload) builds on it.

## Problem

An agent's commands have no terminal: a REPL, `psql`, a full-screen
program, an interactive wizard or `flutter run` (keys `r` and `R`) either
wait for ever or are turned back (`docs/specs/stuck-commands.md`). The
agent cannot drive them, and the person cannot see what it tried.

## What changes

Workers get four Ovra tools (coordinators run no commands):

- `term_open {command, description}` starts the command in a
  pseudo-terminal of its own (120x40 cells) and answers with its id and
  first screen. At most 4 per session.
- `term_send {id, keys, literal?, wait_ms?}` types text and named keys
  (`Enter`, `Tab`, `Escape`, arrows, `C-c`, `M-x`, F-keys) in order, then
  answers with the screen once output stops for 300 ms (2 s at most by
  default, 30 s at most).
- `term_screen {id, history?, wait_ms?}` reads the screen as text with the
  cursor's place, and up to 1000 rows that scrolled off.
- `term_close {id}` stops it.

The screen comes from a vt100 parser in `ovra-pty` and reaches the agent
as `<untrusted origin="terminal">`.

## Rules

The command is decided as the session's own Bash call would be
(`Core::agent_command`, shared with `run_long`), with only a long run's
environment, in the session's folder:

- In a sandbox (the agent runs in one, or the call is contained), it is
  decided and wrapped as Bash; what the agent types stays in that sandbox.
- Outside a sandbox, no rule sees what the agent types later, so the
  person is asked each time (except at Auto, below), whatever rule, quiet mode or Full access
  would allow; the question says so and offers no "Always allow". At
  Bypass (ADR 0024) nothing asks, as for Bash: unless plan first holds,
  and never on a remote machine.
- At Auto, once Claude says it runs in its auto mode, the command is
  decided as a long run's is at Auto (the person's own rules, the person
  asked only where they ask; no "Always asks" list, ADR 0032 amendment
  2026-12-10) and nothing more is asked: Claude's classifier
  judges the `term_open` call and every `term_send`, as it judges every
  Bash call. Ovra's command
  rules read a command's text, which a script the agent writes and runs
  passes as easily as a terminal does, so they are no boundary a terminal
  crosses (ADR 0032). Other agents, Claude not (yet) in auto mode, and
  levels that do not decide at Auto are asked each time as above. Once
  the level no longer decides at Auto, such a terminal takes no more
  keys; the agent opens it again.
  Keys the classifier did not pass (a `term_send` from the agent's
  script, or one the CLI asked about) are refused for such a terminal; a
  `term_open` the CLI asked about is put to the person as above.
  A person's own Claude setting that allows `mcp__ovra__term_send`
  keeps the classifier from seeing what is typed, as `Bash(*)` would.
- The stuck-commands check does not apply: these programs are meant to
  wait for keys.

Stopping, ending or settling the session closes its terminals.

## What the person sees

The task's Terminal tab shows its agents' terminals live, newest first
picked, before the commands its agents ran ("Commands" switches). Typing
in one takes it over; "Take over" does the same. While taken, the agent's
keys are refused (it may still read the screen) until "Give back".
Closing it stops the command. Protocol: `terminals.agents` (request and
event) and `terminals.take`.

## Flutter and React Native (item 19)

Two more worker tools work on a terminal running `flutter run`, `npx expo
start`, `npx react-native start` or Metro (told from its command), so the
agent need not know their keys:

- `app_reload {id, full?}` presses `r` (hot reload; with `full`, `R`, a
  restart, in Flutter; Metro's `r` reloads the whole app), then waits up
  to 30 s for a line printed after the key that ends a reload
  ("Reloaded 2 of 812 libraries", "Hot reload was rejected", "iOS
  Bundled", "Bundling failed"; not Metro's "Reloading", which starts one)
  and answers with the screen, or says the app ended.
- `app_devtools {id}` lists the latest line with a VM Service, DevTools
  or debugger link the app printed, one of each kind.

They type nothing `term_send` could not, so the same owner and take-over
rules apply and nothing more is asked. A DevTools window of its own is
left to the browser tools (`browser_open` on the link).

## Output as a log source

A terminal's output stays in the core as its scrollback
(`terminals.scrollback`), listed by `terminals.agents`. The task's Logs tab
(being built) is to read it from there.

## Not chosen

- Checking each line typed into a shell as a Bash call: the reader cannot
  tell a shell's prompt from a program's.
- Refusing shells and REPLs outside a sandbox: the owner's principle is to
  ask, not refuse.
