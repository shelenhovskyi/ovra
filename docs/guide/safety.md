# Access levels and the sandbox

Two things decide what an agent may do: the **access level** (when it asks
you first) and the **sandbox** (a fence around its commands that holds even
when nobody is asked). Both are in Settings (Cmd+, or Ctrl+,) under
**Access**, for each project. A task's header shows its level on a chip;
press it to change the level of that task.

## The levels

Three levels, like Claude's own modes:

| Level         | What it means                                                                                                                                                                                                                      |
| ------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Ask first** | Reads freely, asks before every change and command.                                                                                                                                                                                |
| **Auto**      | The default. Claude's own auto mode decides each step, as in Claude Code alone; risky steps ask, and so do deploy branches and Ovra's own settings. Ovra's switches widen it. Where a sandbox works, commands still run inside it. |
| **Bypass**    | Does anything you can. Nothing asks. The task's header says Bypass in red.                                                                                                                                                         |

Where a sandbox works, Settings > Access folds two more levels for new
tasks under **Sandbox levels**: **Edit files** (edits its copy, asks before
commands) and **Work alone** (edits its copy and runs commands in the
sandbox). Without a working sandbox a task left at either runs, and shows,
as Auto. Full access, a level of earlier versions, is now Auto.

Once an agent's browser opens a site outside your computer, what it read
there could try to steer it, so for the rest of that run Bypass asks what
Auto would about keys, settings, pushes and leaving the task's folder, and
it starts no task in another project without your card.

A project you clone (Clone, or an `ovra://clone` link) is someone else's
code: it starts at Ask first, or Work alone with a working sandbox (which
runs as Auto if you later turn the sandbox off). Pick Auto for it once you
trust its code.

A task's agents use its level, or less where their role allows less. A new
level holds at once. A running agent that has to start differently for it
(out of the sandbox, say) starts again with its next message, in the same
conversation. A task shows its level in its header when it differs from the
project's; More > Access changes it.

At **Auto**, a step that needs a switch that is off (reading outside the
project, a site that is not allowed, a protected file) shows a card the
first time an agent tries it: **Turn on for this project** turns the switch
on for good, **Run once** lets only this step run, and **Deny**
refuses it. Gemini CLI and Codex keep their own asking mode, and their
questions come to the same card.

When Claude's own safety check stops a step, the card says in plain words
what the agent wanted and why it was stopped, with the exact command under
**Details**. **Run once** lets that step run and **Don't run** skips it;
either way the task goes on, also one that had stopped. When the step is
one of Ovra's own (starting a part or a task elsewhere, a message to an
agent, Keep or Discard of parts' work), **Always allow** lets this
project's agents take such steps without Claude's check from then on;
Settings > Access > Rules lists it. Ovra's steps that only read or talk to
you never go to Claude's check, and no agent asks you to change Claude's
own settings.

Before work that would ask again and again, an agent may propose an
**agreement**: a short list of what its task may use without asking (a
folder outside it, a site for its browser, installing its build in the
simulator, pushing its own branches). **Agree** gives the whole task those
items at once; the activity log keeps each one.

Agents that run as you (Auto and above with no sandbox working) also get
your claude.ai connectors (Docs, Drive, Gmail and the like) and Artifacts, as your own
Claude Code does. Turn them off in Claude's own settings.

Whatever the level, an agent in a copy changes only its copy: your folder
changes when you keep the result.

## More pages under Access

- **Rules**: exceptions checked first, for example "always allow
  `npm test`" or "never read `.env`".
- **Folders**: folders outside the project that agents may read or change.
- **Network**: the sites a sandboxed agent and its browser may reach.
- **Keys**: tokens (an npm token, say) that agents use without seeing
  them. Ovra asks you before an agent uses one.
- **Trust**: whether agents load the project's own settings (`.claude/`,
  hooks, skills, templates in `.ovra/agents/`, tool servers in
  `.mcp.json`). Trust only projects you
  know.

**Activity** in the side panel lists what agents did without asking, and
what left this computer. Steps worth a look come first in a warm box:
what only Auto's or Bypass's own rules allowed, refusals and agents without a
sandbox. Everything else folds into one line you can open; the full log
and **Save as…** keep every entry. Agents send no usage statistics of
Claude's own (`DISABLE_TELEMETRY`) and never update `claude` in the middle
of work (`DISABLE_AUTOUPDATER`); it updates when you run it yourself.

## Public links

An agent can open a public `https://` link to one of its dev servers
(for a webhook, or a phone away from your network) through your own
`cloudflared` or `ngrok`. Anyone with the link reaches the server, so
the first try asks: **Always allow** turns it on for the project (the
`PublicLink` rule under Rules; remove it to turn it off, or add a deny
rule). Preview shows each open link with **Stop**. A link closes when
you stop it, when its server stops or restarts, when the task ends and
when Ovra quits; if Ovra crashes, the program keeps running until you
end it.

## Schedules, remote machines and the phone

- A **schedule** starts its runs at the project's level, at most Auto, as
  nobody watches them start. **Run at Bypass** on a schedule at set times
  lifts that for its runs.
- A **remote machine** gives Auto at most. **Bypass on this machine**, in
  Settings > Access of its window, gives Bypass there. A
  machine without a sandbox runs no agent until you turn on **Run without
  a sandbox** for it.
- The **phone** changes a task's access only when its agent asks, and never
  to Bypass, until you turn on **Change access from the
  phone** in Settings > Phone.

## The sandbox on each system

| System  | Sandbox                                                                                                          |
| ------- | ---------------------------------------------------------------------------------------------------------------- |
| Linux   | On whenever it works, through bubblewrap, Landlock and seccomp. Install `bubblewrap` if Ovra says it is missing. |
| macOS   | Off until you turn it on in Settings > Access (Seatbelt). It needs one extra sign-in for Claude inside it.       |
| Windows | In progress: a separate sandbox user. Some gaps remain.                                                          |

The agent's own browser always runs in the sandbox, whatever the level.
Everything else works without one: a task without a sandbox says **No
sandbox** in its header, and its commands can reach whatever your user
account can.

## What leaves your computer

Ovra has no servers, no accounts and no telemetry. Each agent sends your
task and the files it reads to its provider (Anthropic for Claude), under
your own account, as it always does. If `ANTHROPIC_API_KEY` is set, Claude
bills that key instead of your subscription, and Ovra warns you. See
[PRIVACY.md](../../PRIVACY.md).

## Keys on screen

When an agent shows a key, a password or an access code (also one inside a
link, like `?code=` or `?token=`), Ovra draws it as dots in the
conversation and on the phone; press it to see it, press again to hide it.
Copying it, a code block's Copy and opening the link still give the real
value. Notifications never show it. Agents are told to put such a value in
an answer only when you asked for it.
