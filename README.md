# Ovra

An agent-first IDE: you say what you want, agents do the work, and you
decide what to keep. Rust core, Tauri 2 shell, Svelte 5 UI, and a headless
mode that runs the same UI in a regular browser.

![Ovra: the task list on the left and the conversation with a project's Coordinator](site/public/screenshots/coordinator.png)

**Website and docs:** https://shelenhovskyi.github.io/ovra/

## Status

Pre-alpha. There are no releases yet: you build Ovra from source, and
things change from week to week. Try it, break it and tell us what you
think.

## How it works

- **One window, every project.** Each open project is a mark on the
  project rail, with a count only when something waits for you there;
  projects with nothing going on wait behind **+N**. Beside the rail, the
  picked project's **Coordinator** comes first, then its tasks, and a split
  task shows its agents on branches under it. Tell the Coordinator what you want (Cmd+N or Ctrl+N from anywhere). It answers quick questions itself
  and, at Auto and above, does small work itself as Claude Code would. It
  starts tasks, splits big ones among **agents**, follows them, answers their
  questions and asks you only what it cannot decide.
- **Groups and Home.** Projects that belong together (an app and its
  backend) form a **group**, made when you open a folder of repositories or
  on one press when open projects share a folder; drag, rename and Ungroup
  in the list. Each keeps its own Coordinator and tasks. The group's
  Coordinator reads them all and hands each part of an ask to the right
  project's Coordinator; **Home**, on top of the rail, does the same over
  every project, reading the files only of projects in no group. A wall
  keeps groups apart: agents never read or change another group's
  projects. A project of a group can be **Read only**: agents read it,
  and nothing starts in it or writes to it at any level.
- **Agents work in their own copies.** Each agent gets a git worktree in the
  project's `.ovra-copies/` folder, so your files change only when the
  result is kept. A small task can also run **In my folder**, with one agent
  and no copy.
- **Speak instead of typing.** On a Mac with macOS 26 a microphone sits
  beside Send: the Mac turns speech into text by itself, offline. Its own
  model also names tasks there, so naming spends nothing of your plan.
- **Later** keeps work you do not want started now: the clock button
  beside Start keeps what you typed under the project's tasks, and Start on
  it begins the task when you are ready.
- **Needs you** is the one place for what waits for you: a question, a
  request, a result to review. The title bar counts it; Next (Cmd+J or
  Ctrl+J) walks you through it.
- **Keep, or look first.** By default Ovra keeps a finished agent's work
  by itself when nothing about it needs you (the check passed, no protected
  files changed, no tests weakened, nothing that looks like a key, no clash), and Undo takes it back. Finished work
  ends the task's conversation as **Ready to look at**; **Look** opens it
  over the window, before and after pictures first and the diff a tab away,
  with **Keep**, **Ask for changes** or **Discard**, and walks you on to the
  next task, the ones Ovra kept included. A split task keeps all its agents'
  work at once. An optional check (your tests, or a second agent) runs
  before Keep.
- **Pull requests.** In a private repository on GitHub or GitLab with
  `gh` or `glab` signed in, a task's kept work goes on its own pull
  request instead of your folder: a draft from the first Keep, ready
  once the task is done, with server CI and review comments sent back to
  its agent. The line above the task's reply box has **Merge**, the
  comments that wait for you and the agent's replies to **Post**. Below
  Auto the first push is your Keep. More in the Coordinator's setup says
  where tasks end and whether Ovra merges green pull requests by itself.
- **A conversation like a chat.** Edit a message you sent, and the agent
  answers what changed, or go back to before it, files and conversation,
  with Undo. React with an emoji; a 👍 on its latest answer is
  a yes. Agents react too. Files, pictures, videos and PDFs named in the
  conversation open over it, as in Quick Look, to copy, open in another
  app or show in Finder.
- **Git in your words.** "Commit and push" or "merge feature into dev":
  Ovra makes the commit, the merge commit and the push with your git, so
  agents never run git or hand it to you.
- **Access levels** say how freely agents work: **Ask first**, **Auto**
  (the default: Claude's own auto mode decides, and Ovra's switches widen
  it, each asked for the first time it is needed) and **Bypass**, like
  Claude's own modes. At Auto, deploy branches and Ovra's own settings
  still ask. A sandbox
  (bubblewrap, Landlock and seccomp on Linux, Seatbelt on macOS) can hold
  agents' commands inside the task's copy.
- **Speed and your agents.** Per project, **Speed** (Lightest, Saver,
  Standard, Fast, Fastest) sets the models, effort and how widely the
  Coordinator splits. Templates say who does what, for example "Claude plans,
  Codex writes the code, Gemini checks it".
- **One set of limits for the computer.** Settings > Computer sets how
  many agents, builds and simulators run at once across all projects (a
  long build or test run keeps its place until it ends); more wait their turn, and new work waits while memory is short. The
  title bar says "Low memory" only after a minute of it. Simulators
  agents started turn off when idle, and agents reuse the project's own
  simulator instead of making and deleting one per check; one that grew
  past 10 GB shows with Clean.
- **Agent tools.** Agents get their own sandboxed browser (console with
  source-mapped stacks, network, storage), terminals whose screen they
  read and you can take over, hot reload for Flutter and React Native
  apps, a profiler for Python, Node and Go commands (a flame graph in the
  task's Monitor tab), a debugger for Python and built programs through
  the debugpy or lldb-dap you installed (breakpoints, stepping, the
  stack and values), the project's dev servers, one log per task (servers, page
  consoles, long runs and the project's docker compose containers), the work folder's
  databases (Postgres, MySQL and SQLite: read freely, change local data,
  snapshots before a schema change, remote ones ask you), public links
  to a dev server through your own cloudflared or ngrok (for webhooks and
  phones; asks you first, Stop in Preview), and the iOS
  simulator on a Mac with Xcode (tap and type, logs, crash reports,
  device settings, Instruments profiles, and Xcode's own tools). An agent
  can chain these tools in one short Python script and get back only the
  summary; each call is checked and logged as if made
  on its own.
- **Tool servers' own screens.** A project's stdio MCP server whose tool
  brings a screen (MCP Apps) shows it under that call in the conversation,
  served from a separate origin on this computer. A call the screen makes
  asks you on the task's card, naming the screen; your saved Always allow
  and deny rules count, the task's access level does not. Where the
  agents' network is limited, a screen waits for **Show screen**.
- **A light IDE beside it.** The side panel holds Changes, Files with an
  editor and language servers, Terminal, Preview (pages agents and the
  Coordinator show you open there, never in another browser; a page a task
  made shows without a dev server and reloads as it changes; Point at
  tells the agent which part to change; Follow shows where the
  agent clicks and types, as it does), Simulator on a Mac with Xcode, Logs, Data (what agents
  ran on your databases, with Undo for snapshots) and Activity. Search,
  a git panel and the command palette are a shortcut away. Buttons in the
  title bar hide or show the task list, the conversation and the side panel.
- **Themes.** Settings > General > Themes changes colours, corners,
  spacing and fonts, or takes a theme an agent made; the whole window is
  the preview, and colours that grow hard to read are flagged with Fix.
- **Extras, off until you turn them on**: a phone companion on your local
  network (answer requests, reply and edit from your phone), extensions
  (formatters, linters, language servers, file screens, background
  helpers), scheduled tasks, tasks across several repositories, several
  attempts at one task, agents in Claude's cloud, and projects on other
  machines over SSH.

Agents run through tools you install and sign in to yourself: the
[Claude Code](https://claude.com/claude-code) CLI first, and Gemini CLI and
Codex over ACP. Ovra never sees your sign-in, and usage counts against
your own plan.

**Known limits**

- The sandbox is on by default on Linux. On macOS it is off until you turn
  it on in Settings > Access. The Windows sandbox is in progress.
- Gemini CLI and Codex support is early. Extensions are early, and their
  screens run on Linux only for now.
- On macOS and Windows, agents' Python scripts are contained by the
  interpreter only, not by the OS sandbox as on Linux.
- A read only project is held against agents' file tools at every level;
  without a sandbox, a shell command could still write there.
- Go back to here is not offered in a task split into parts, and an agent
  that does not report where its conversation stands (an ACP agent, a
  conversation from before) keeps its memory of the later turns: only the
  files go back, In my folder.
- Tool server screens show only for stdio servers in `.mcp.json`, in the
  window: HTTP servers and the phone show the text result.
- A task across several repositories, and a public repository's first
  Keep, still land in your folder rather than on a pull request.
- Import brings in projects and settings, not yet the tasks and
  conversations an export holds.
- Scheduled tasks run only while Ovra runs; turn on Open at login in
  Settings > General. On a Linux desktop without tray icons (GNOME without
  AppIndicator), a window closed with Keep running on comes back only by
  starting Ovra again.

## Try it

You need Rust, Node.js 22, pnpm, [`just`](https://just.systems) and the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). On Ubuntu,
`scripts/cloud-setup.sh` installs everything. Install the `claude` CLI and
sign in to it once.

```sh
pnpm install
just dev                 # the desktop app
just dev-headless        # or: core + UI in a browser, open the printed OVRA_URL
```

Then follow [Your first task](docs/guide/first-task.md). The whole
[user guide](docs/guide/README.md) covers how tasks run, access levels, and
Keep and Undo.

To work on Ovra itself:

```sh
just test                # unit tests
just e2e                 # Playwright against headless mode
just lint                # everything CI lints
```

## How Ovra is built

Ovra is an IDE for working with agents, and it is built the same way. Most of
the code, tests and docs are written by Claude agents working in parallel,
each in its own git worktree. One human maintainer sets the tasks, makes the
architecture decisions, reviews the results and is responsible for what lands.
Agent commits are authored by Claude, so the history shows exactly that.

The process is public: the agents' rules in [`CLAUDE.md`](CLAUDE.md), the
goal in [`docs/vision.md`](docs/vision.md), the decisions in
[`docs/adr/`](docs/adr/), the agent roles in
[`.claude/agents/`](.claude/agents/) and UX reviews by persona agents in
[`docs/ux-reviews/`](docs/ux-reviews/). Every change passes the same automated
gates: tests with time budgets, end-to-end tests, a speed gate on a 100k-file
repository, lints, license and architecture checks. More in
[AI_POLICY.md](AI_POLICY.md).

## Privacy

No telemetry, no accounts, no Ovra servers. AI requests go from your own
agent CLI to its provider under your account. Any future telemetry will be
opt-in. Details in [PRIVACY.md](PRIVACY.md).

## Contributing

Bug reports, fixes and docs are welcome; please discuss features first in
[Discussions](https://github.com/shelenhovskyi/ovra/discussions). See
[CONTRIBUTING.md](CONTRIBUTING.md), the [Code of Conduct](CODE_OF_CONDUCT.md)
and [GOVERNANCE.md](GOVERNANCE.md). Report vulnerabilities privately as
described in [SECURITY.md](SECURITY.md).

## License

Apache License 2.0: see [LICENSE](LICENSE) and [NOTICE](NOTICE).
