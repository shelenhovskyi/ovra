# 0026. The task boundary: the sandbox decides, not the command's text

- Status: accepted. The owner chose this model on 2026-12-04 ("agreement
  plus boundaries", model B of the permission rethink); the Mac spike
  (step 0 of `docs/specs/task-boundary.md`) passed the same day.
- Date: 2026-12-04
- Amended by: ADR 0032 (Auto: Claude's auto mode decides, switches widen it)

## Context

Full access (ADR 0019) and quiet mode without a sandbox (ADR 0015) decide
a command by reading its text. Lexical checks must be conservative to be
safe, so they ask about everyday commands; each review that closes a
bypass widens a rule and adds false asks. Answers belong to one request,
so parts, retries and relays ask again. Details and today's cases:
`docs/specs/task-boundary.md`.

## Decision

- **Three levels:** Ask first, Within bounds, Bypass. Edit files, Work
  alone and Full access read as Within bounds.
- **A boundary per task**, computed by the core: the task's and its parts'
  copies, its own temporary folder and build caches to write; the main
  folder, toolchains and the agent's skills to read; never keys, Ovra's
  data, other tasks' copies, agent settings or git hooks and config.
- **The sandbox holds it.** File tools are checked exactly by path;
  commands are not read but run, each one, in the platform sandbox with
  the boundary as profile (`updatedInput`). The agent's own process runs
  outside it with its own login. Seatbelt is trusted for this on macOS,
  with bubblewrap on Linux.
- **Questions only on crossing:** the sandbox's refusal, with the real
  path or host, becomes one question; the answer is a grant of the task or
  the project. Only the person makes grants; an accepted agreement is a
  set of grants.
- **Without a sandbox** commands ask at Within bounds unless they only
  read or match an agreed prefix.

## Amends

- **ADR 0015:** quiet mode becomes Within bounds; Seatbelt joins the
  trusted sandboxes; the unsandboxed opt-ins end below Bypass.
- **ADR 0019:** the four-level ladder and Full access's "Always asks" list
  become the boundary's "never inside" list, held by the OS.
- **ADR 0024:** Bypass unchanged.

## Consequences

- No lexical classifier in the path of decisions; `policy/full.rs` goes.
- A command that stays inside runs unasked even where Work alone asked.
- A sandbox bug is a hole; a command's network use follows the netproxy
  list as before.
- On a Mac the sandbox must be on for Within bounds; it no longer costs an
  extra sign-in, since the agent's process stays outside it.

## Amended by ADR 0032 (2026-12-05)

Auto (`docs/specs/auto-level.md`) is the default level; see ADR 0032 for
what it changes here.
