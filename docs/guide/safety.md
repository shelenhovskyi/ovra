# Safety

Two things keep Claude in check in Ovra: **questions** (Claude asks you
before it does something) and the **sandbox** (a fence around Claude that
holds even when nobody is asked). Both live in Settings (Ctrl+, or Cmd+,)
under **Safety**, for each project.

## The three Safety levels

"How freely can Claude work here?" has three answers:

| Level                   | What it means                                                                                          |
| ----------------------- | ------------------------------------------------------------------------------------------------------ |
| **Ask me first**        | Claude asks before every edit and every command. This is where every project starts.                   |
| **Ask before commands** | In a separate copy, Claude edits files without asking but still asks before commands and web requests. |
| **Work on its own**     | Claude does what the sandbox can contain without asking.                                               |

Some things always ask, whatever the level:

- edits and commands in a task that runs **In this folder**, because they
  land in your own files, where your tools may pick them up at once;
- anything the sandbox would not contain, such as changing git history or
  a protected file (`.git/hooks`, `.claude/`, `CLAUDE.md`, editor and
  other agents' settings);
- the first use of a key (see Keys below).

The two quieter levels only work where Ovra trusts the sandbox: today that
is Linux, with the network limited. Elsewhere Ovra keeps asking, whatever
the level says. Whatever Claude did, its changes still wait for your Keep.

## Rules, Network, Keys and Trust

Under the levels, Settings > Safety has four more pages:

- **Rules**: exceptions to the level, checked first, for example "always
  allow `npm test`" or "never read `.env`". **Always allow** on a request
  card adds such a rule; remove it here.
- **Network**: the hosts a sandboxed agent may reach. Everything else is
  refused.
- **Keys**: tokens (an npm token, say) that agents use without seeing
  them. Ovra asks you before an agent uses one.
- **Trust**: whether Claude loads the project's own Claude settings (its
  hooks, rules, commands and skills), and **Stop trusting**. Trust only
  projects you know. Once you press **Got it** on the trusted card in
  Tasks, it stays here only, until the settings change and Ovra asks again.

## The sandbox on each system

Each task says whether it runs in a sandbox. When it does not, you see
"No sandbox: the agent can change anything you can", and Claude can reach
whatever your user account can. It still asks before each change.

| System  | Sandbox today                                                                                                      |
| ------- | ------------------------------------------------------------------------------------------------------------------ |
| Linux   | On, through bubblewrap, Landlock and seccomp. Install `bubblewrap` if Ovra says it is missing.                     |
| macOS   | **Off.** It is written but not yet checked on a real Mac, so tasks run without a sandbox for now.                  |
| Windows | In progress: a separate sandbox user. Some gaps remain (DNS, local services), and Research does not run there yet. |

Because the macOS sandbox is off, "Ask before commands" and "Work on its
own" change nothing on a Mac yet.

## What leaves your computer

Ovra has no servers, no accounts and no telemetry. Claude sends your task
and the files it reads to Anthropic, under your own Claude account, as
Claude Code always does. If `ANTHROPIC_API_KEY` is set, Claude bills that
key instead of your subscription, and Ovra warns you. See
[PRIVACY.md](../../PRIVACY.md).
