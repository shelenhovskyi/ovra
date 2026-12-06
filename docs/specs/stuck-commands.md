# Commands that wait for input nobody can give

Status: approved 2026-12-02. The env part only narrows what commands do;
the owner picked variants C + D from the prototype (project files
`ovra/stuck-commands/index.html`).

An agent ran `git commit` without a message: git opened an editor and the
agent waited for about 7 minutes. The existing stuck hints
(`docs/specs/stuck-and-resume.md`) would have said "Nothing new" only
after 10 minutes, and only as a hint.

## No prompts (done)

Every agent session, Claude's and ACP agents', gets
`ovra_core::no_prompts::NO_PROMPTS_ENV` on top of what its sandbox keeps:
`GIT_EDITOR=true`, `GIT_SEQUENCE_EDITOR=true`, `GIT_TERMINAL_PROMPT=0`,
`GCM_INTERACTIVE=never`, `GIT_PAGER=cat`, `PAGER=cat`,
`GH_PROMPT_DISABLED=1`, `PIP_NO_INPUT=1`,
`DEBIAN_FRONTEND=noninteractive`. With them, `git commit` without a
message fails at once ("Aborting commit due to empty commit message").

Left out on purpose: `CI=true` (changes how package managers and test
runners behave), `npm_config_yes` (lets `npx` install without asking, a
loosening), `EDITOR`/`VISUAL` (the person uses them in the terminal
fallback).

## Signals Ovra can see without a model

From the stream-json events, the process tree it already samples for
`resources.sample`, and exit codes:

1. Sure: a child of the agent is an editor or password prompt
   (vim, nano, less, ssh-askpass, sudo, ...) with no terminal and no CPU
   for 20 s.
2. Sure: the command text will ask before it runs (`git commit` without
   `-m`/`-F`, `git rebase -i`, `npm init` without `-y`, a test runner in
   watch mode).
3. Likely: the agent waits on (sleeps, polls) a background command that
   already ended.
4. Likely: an open tool call whose process tree uses no CPU for minutes.
5. Unsure: a long command with CPU; silence without a tool call (exists).

Windows: `true` and `cat` come with Git for Windows; where git cannot
find them it fails with "unable to start editor", which is still quick.

## Turned back before they run (variant D, done)

The owner picked C + D (2026-12-02). `crates/core/src/agents/prompts.rs`
reads an agent's command in `AgentHost::before_tool` (every call, whatever
the policy or access level) and refuses, with what to do instead, what
would surely wait: an editor run directly (`vim`, `nano`, ...),
`git commit` without a message (`-m`, `-F`, `-C`, `--no-edit`, `--amend`
keep or give one), an annotated tag without one, `--patch` and
interactive modes of `git add`/`checkout`/`reset`/`restore`/`stash`/
`clean`, `git rebase -i`, `git mergetool`/`difftool`,
`git config --edit`, `crontab -e`, `kubectl edit`, `systemctl edit`.
Input from a pipe, a batch editor (`vim -es`, `emacs --batch`) and an
editor variable set in the command itself run as usual; so does anything
the reader does not follow (`$(...)`, here documents, subshells). The
variables above are the backstop for what the reader misses.
The refusal points to `term_open` (`docs/specs/agent-terminals.md`): a
program meant to wait for keys runs there, in a terminal the agent types
into, and this check does not apply to it.

## Stopped while they wait (variant C, done)

The resource sampler (`crates/core/src/resources/`, every 2 s while a
session runs) also lists, per agent tree, the processes named in
`ovra_core::no_prompts::PROMPT_PROGRAMS` (editors and password prompts;
`ResourceSample::prompting`). Pagers are not on it: without a terminal
they print like `cat` and sit idle only while what feeds them is slow, so
stopping one would break a working pipeline. One that uses at most 1 % CPU for
20 s while its agent works through Ovra (not in a terminal session, not
waiting for an approval) is stopped through `ResourceMonitor::stop`, which
ends only that pid, and only if it is still in that agent's tree and still
that program. Ovra never stops the agent itself.

Then:

- the transcript gets `command_stopped { program, seconds }`, shown as one
  quiet line ("Ovra stopped vim after 20 s: it waited for input");
- the agent is told why: Claude through the `ovra_after` hook, registered
  for `PostToolUse` and `PostToolUseFailure` (the call usually fails),
  whose added context Ovra fills once; an ACP agent only sees its command
  fail.

The program is killed, not asked to end: nobody typed anything into it,
and one that ignores a polite signal would otherwise be "stopped" again
every 20 s. A batch editor (`vim -es`) that waits on slow input for 20 s
would be stopped too; agents rarely run one.

Busy CPU, the program ending, or the agent leaving `working` starts the
20 s again. Everything less sure (a long command, silence) stays the
existing quiet hint (`docs/specs/stuck-and-resume.md`).
