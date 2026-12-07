# Agreements: the task's boundary, agreed before the work

Status: built 2026-12-06 (step 4 of `docs/specs/task-boundary.md`, ADR
0026). The owner asked for it on 2026-12-04: "let the agent ask in plain
words and agree with the person how to work". Settings requests, the
other half of that ask, are `docs/specs/settings-requests.md`.

## The idea

Inside its boundary a task runs unasked; a call that crosses it asks
(`docs/specs/task-boundary.md`). When an agent knows the work will cross
it (a toolchain's folder, the docs site its browser reads, installing its
build in the simulator, pushing its branch), it proposes an agreement
first. The person agrees once, on one card, and the boundary of the whole
task (its lead and every part, also parts started later) is wider from the
next call on. Nothing in an agreement is text in a prompt: each item is a
grant Ovra holds.

## Items

The tool `propose_agreement` (MCP, every role, loads on search) takes 1 to
8 items and one line of reason:

- `folder` (`path`, absolute; `write`): a grant (`agents.grant`). Refused
  at once by the same checks: keys and logins, a `.git` folder, Ovra's
  data, a home folder or one holding it, and to write, what runs as the
  person, the project and task copies; only where commands run in the
  sandbox. A folder not made yet gives nothing until it is there (Linux).
- `site` (`host`, `port`): the task's browser door
  (`browser.allow_site`), never the project's network list. A site the
  commands need is a settings request.
- `ovra_tool` (`name`): one of Ovra's tools that ask first, from a closed
  list: `simulator_install`, `simulator_launch` (the build runs as the
  person, outside the sandbox).
- `push_branch`: Ovra's `push` to each part's own branch
  (`ovra/<task>/<name>`), as an `auto` push rule, with or without a
  sandbox (from Auto up the task's own branch needs no agreement). On a
  remote machine the push still asks. A shared branch, a pull request's branch and a
  project's `ask` or `deny` rule still decide as before.

Anything else (levels, rules, models, commands, edits) is refused with the
reason: inside the boundary every command and edit runs already, and other
settings are a settings request. A settings request never carries
`ovra_tool` or `push_branch`, and only Ovra asks for a folder there.

## The card

A question only the person answers (`must_answer`, `agreement`): each item
in Settings' words, a loosening with its risk line, and Agree, Not now and
Other (the person's words go back to the agent). Agree makes each item as
the person, with the same methods the access menu and Settings use;
`ovra_tool` and `push_branch` through `agents.agree`, kept on the task
(`SessionInfo::agreed`) as its grants are. Each is a line in the activity
log; what an item lets run is logged as decided by "Agreed in this task".

## Not now

- Listing agreed items and grants in the task's access menu with Remove;
  until then an agreement lasts as long as its task.
- macOS: a grant the sandbox refuses (a folder not made yet, a written one
  in a git repository) fails the task's commands; Seatbelt's profile should
  skip it as Linux does (`platform:macos`).
- Folders for the whole project from an agreement.
- Items for network ports, devices or other repositories.
