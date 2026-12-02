# Conversations from the terminal

Status: built. The owner approved the feature with the list of forgotten
features on 2026-12-02 (item 5); the details are the agent's choice.

People also run `claude` in a terminal. Those conversations should not be
lost to Ovra, and a task Ovra ran should be able to go on in a terminal.

## Continue here

Earlier tasks shows a group **From the terminal**: the project's Claude
conversations that Ovra did not start, newest first, at most 20. The search
field filters them by name too. **Continue here** takes one in as a stopped
task in the main checkout (direct mode, like "In my folder"). Its next
message runs `claude -p --resume <id>`, so the agent remembers everything;
the task's conversation in Ovra starts with Ovra's note that the earlier
messages show only in the terminal.

- `agents.from_terminal { project }`: the runtime reads
  `<account folder>/projects/<folder key>/*.jsonl` for the project's account
  (`CLAUDE_CONFIG_DIR` of an added account, else the default one). It reads
  the first 64 KiB of each file for the name: a `custom-title`, else a
  `summary`, else the person's first message (no `isMeta`, sidechain or
  `<command-…>` text), cut to 80 characters. Nothing else leaves the file,
  and the login is never read (ADR 0006).
- Left out: files whose entries name another `cwd` (two folders can share a
  key), files with an `entrypoint` of `sdk-…` (`claude -p` and the SDKs,
  Ovra's own sessions among them), files without a message of the person's,
  links, and ids Ovra's kept sessions have.
- `agents.take_from_terminal { project, id }` takes only an id that the list
  gives at that moment, so no other text reaches `--resume`; ids are letters,
  digits and dashes and never start with a dash. Taking it twice answers the
  same task.
- The agent's own `--setting-sources` rule applies on resume as for every
  session: the project's settings load only when the person trusts it.

## Continue in terminal

A task's More menu has **Continue in terminal** once the task has stopped
and the agent said how to resume it. Ovra opens a terminal in the project's
terminal panel, in the task's folder (its own copy for a part), that runs
`claude --resume <id>` directly, not through a shell, so nothing in it is
parsed by one, with only the absolute folders of `PATH` (no `.` that would
find a helper an agent planted). It runs as the person, without Ovra's
sandbox, like any terminal: Claude asks the person itself. Unless the task
worked in the main checkout of a project the person trusts (and its
settings are unchanged since), it adds `--setting-sources user
--strict-mcp-config`, so the folder's `.claude/settings.json`, hooks and
`.mcp.json` servers do not load: a part's own copy never loads them. The
terminal is then like any other tab.

`agents.continue_in_terminal { session, size }` answers the terminal's id;
the UI adds it as a tab that takes the running terminal back (like a tab
after a reload). Refused while the task runs, before the agent named its
conversation, for a task outside the main checkout whose folder is no
longer known after a restart, and, for any task in the main checkout
(research and leads too), while another agent writes it.

The phone companion refuses all three requests: the computer's own
conversations and terminals stay there.

## Known limits

- A conversation that still runs in a terminal can be taken in; then two
  processes write it. The list shows when each changed last.
- What happens in the terminal does not show in the task's conversation in
  Ovra.
- While `claude` runs in that terminal, nothing stops the task from being
  continued in Ovra too, or another agent from starting in the main
  checkout: the terminal is the person's, as any other terminal tab.
- A sandboxed agent writes its own conversations into the same folder of
  the account, so it could leave a file that lists under From the terminal
  with any name. Continuing it carries that text into a conversation; the
  agent still asks the person before it acts on anything.
- A name set later in a long file (past the first 64 KiB) is not seen.
