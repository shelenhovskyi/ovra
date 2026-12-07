# Extension agent tools written in Python

Status: accepted 2026-12-07 (owner: "yes, with http_get"). The owner took
the idea ("both" of the Monty follow-ups,
`/mnt/project-files/ovra/research/monty-uses.md`, idea 3) and asked for
`http_get` to the hosts accepted at Add in the same step. Builds on `docs/specs/extensions.md`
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
    folder, read only, opened following no link; the protected paths
    and the files that usually hold secrets (keys, `.env`, Ovra's data)
    are refused. The person's own deny rules for reads are not applied,
    as for a reading program tool.
  - `logs`: `logs(source=None, level=None, grep=None, limit=100)`, the
    task's log as `logs_read` reads it.
  - `settings`: `settings()`, the extension's own settings.
  - `http`: `http_get(url)` returns `{"status": n, "body": text, "cut": bool}`. Only
    `https://` on port 443 to a host the tool names in `"hosts"` (exact
    names, public DNS, at most 16, the same check as `background.hosts`),
    through the netproxy's own checks (the address it resolves to must be
    public: no loopback, private, link-local or metadata addresses). GET
    only, no cookies, no credentials, no redirects followed; the body is
    cut to 1 MiB and read as UTF-8 (lossy). At most 20 calls a run.
- A Python tool whose `uses` only read runs without asking at every level,
  like `"reads": true`, and with or without a sandbox: Ovra knows exactly
  what it can reach. The sentence on the extension's page comes from
  `uses`: "Gives agents the tool "emulator_errors". It runs a Python
  script that reads the task's files and the task's log without asking."
  A tool with `http` says "fetches pages from api.example.com" ("can send what
  it reads to api.example.com" when it also reads), and is decided by
  the task's access like a program tool: the hosts are accepted with the
  extension at Add, and a new host is reach. A run's fetches take 30 s
  at most together.
- A file read goes through no link (a link on the way is refused), so
  the name checked is the file read; a listing leaves out the kept
  paths. What the script returns, settings included, reaches the agent:
  an extension keeps no secret in a text setting.
- Reach (what makes the person look again on update): a new Python tool,
  a changed `uses`, a host not accepted before, a changed description. A change to the `.py` file
  alone is not reach: whatever it does stays within `uses`.

## Live drafts

An agent's draft in `.ovra/extensions/` may add Python tools and try them
at once with `ext_try` (no card, as for a reading program tool today),
since the script cannot do more than its `uses`. In a session, a name
once run unasked runs only a Python tool that reads, so a draft changed
between the decision and the call into a program tool runs nothing. A
draft's tool with `http` reaches only the hosts the draft's card showed
the person ("fetches pages from ..."): they are the agent's own words, so
a draft whose hosts grow asks again before it is live, and a call that
fetches still asks like any tool that does.

## Where it lives

- `crates/core/src/ext/manifest.rs`: `python`, `uses` on `AgentTool`
  (`run` optional, exactly one of the two), checks and sentences.
- `crates/core/src/ext/agent_side.rs`: a Python tool runs through the
  core's code runner with the `uses` functions as the host.
- `docs/specs/extensions.md` ("Agent tools") and ADR 0031: amended.
- Security review by the reviewer agent (manifest and reach are
  security code).

## Depends on

The code mode worker (`docs/specs/code-mode.md`), on every OS since the
owner's "enable everywhere" (2026-12-07): confined by the OS on Linux,
by the interpreter and its own process on macOS and Windows.

## Tests

Manifest checks (exactly one of `run`/`python`, known `uses`, file inside
the folder), reach and sentences (snapshots), a Python tool run with the
fake code runner (inputs, `uses` functions only, protected path refused,
`http_get` to a host not named refused), the netproxy fetch (scheme, port,
host, private address, body cap),
one real Monty test in `crates/code-mode`, `ext_try` on a draft's Python
tool.

## Not now

POST or other methods, headers, secrets in requests; Python `agent_server`; Python log sources or side tabs.
