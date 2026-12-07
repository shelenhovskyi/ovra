# Extension agent tools written in Python

Status: proposed 2026-12-07. The owner took the idea ("both" of the Monty
follow-ups, `/mnt/project-files/ovra/research/monty-uses.md`, idea 3);
this spec waits for the owner's yes. Builds on `docs/specs/extensions.md`
("Agent tools") and `docs/specs/code-mode.md` (the Monty worker).

## Problem

An extension's agent tool today runs a program (`run.program`) with the
agent's rights: in the sandbox where there is one, as the person where
there is none. So a tool that only reads and sums up a file still needs
the person's Allow (unless `reads`), a tool that names `${ext}` refuses
to run in a sandbox, and an agent's live draft (`.ovra/extensions/`)
either runs scripts from its own folder or cannot have tools at all.

## What changes

A tool may name a Python file instead of a program:

```json
{
  "name": "emulator_errors",
  "description": "Errors from the Firebase emulators' log, newest first.",
  "python": "tools/errors.py",
  "inputs": [{ "name": "limit", "type": "number", "default": "20" }],
  "uses": ["read_files", "logs"]
}
```

- `python` and `run` are exclusive. The file is the extension's own, read
  by Ovra from the copied folder (hashed with the rest), never by the
  script.
- It runs in the code mode worker (Monty, no files, network, environment
  or imports; Landlock and seccomp on Linux), 10 s, 100 calls. Inputs are
  globals by name (numbers as numbers). The last expression is the
  answer, wrapped as untrusted text like a program's output, cut to
  64 KiB.
- The script calls only the functions its `uses` names; each goes back to
  Ovra and answers for the caller's task:
  - `read_files`: `read_file(path)`, `list_dir(path)` in the caller's work
    folder, read only, through the same path checks as Ovra's own tools;
    the protected paths (keys, `.env`, Ovra's data) are refused.
  - `logs`: `logs(source=None, level=None, grep=None, limit=100)`, the
    task's log as `logs_read` reads it.
  - `settings`: `settings()`, the extension's own settings.
- No `http_get` in this step: a tool that reaches the network keeps a
  program and its rules. It can come later through the netproxy with the
  hosts the person accepted, as background extensions do.
- A Python tool whose `uses` only read runs without asking at every level,
  like `"reads": true`, and with or without a sandbox: Ovra knows exactly
  what it can reach. The sentence on the extension's page comes from
  `uses`: "Gives agents the tool "emulator_errors". It reads the task's
  files and log, and nothing leaves this computer."
- Reach (what makes the person look again on update): a new Python tool,
  a changed `uses`, a changed description. A change to the `.py` file
  alone is not reach: whatever it does stays within `uses`.

## Live drafts

An agent's draft in `.ovra/extensions/` may add Python tools and try them
at once with `ext_try` (no card, as for a reading program tool today),
since the script cannot do more than its `uses`.

## Where it lives

- `crates/core/src/ext/manifest.rs`: `python`, `uses` on `AgentTool`
  (`run` optional, exactly one of the two), checks and sentences.
- `crates/core/src/ext/agent_side.rs`: a Python tool runs through the
  core's code runner with the `uses` functions as the host.
- `docs/specs/extensions.md` ("Agent tools") and ADR 0031: amended.
- Security review by the reviewer agent (manifest and reach are
  security code).

## Depends on

The code mode worker runs only on Linux until the owner decides about
macOS and Windows (card in the thread, 2026-12-07). Until then a Python
tool answers there that running code is not available, so on a Mac the
main win (works without a sandbox) waits for that decision.

## Tests

Manifest checks (exactly one of `run`/`python`, known `uses`, file inside
the folder), reach and sentences (snapshots), a Python tool run with the
fake code runner (inputs, `uses` functions only, protected path refused),
one real Monty test in `crates/code-mode`, `ext_try` on a draft's Python
tool.

## Not now

`http_get`; Python `agent_server`; Python log sources or side tabs.
