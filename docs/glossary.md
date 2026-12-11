# Glossary

- **Core** - the Rust library (`ovra-core`) that owns all state and logic.
- **Front end** - anything that drives the core: the Tauri window, a browser in
  headless mode, or a test.
- **Frame** - one JSON message on a transport (request, result, error or event).
- **Headless mode** - core + UI served by `ovra-daemon` to a regular browser.
- **Coordinator** - the agent per project that answers, splits a task among
  agents, follows them and asks the person only what it must (ADR 0027, 0028).
- **Lead** - the agent a task starts with; it splits the task among agents and
  decides for them. Its messages to them say "Lead" (code and the protocol
  still say coordinator: `MessageFrom::Coordinator`); never "Coordinator",
  which is only the project's conversation.
- **Agent (of a task)** - one of the agents a task's lead started, in
  its own copy; they hang under the task in the list, and the side tab
  **Agents** shows one of them. The person never reads
  "part", "worker" or "subtask" for it (code and Ovra's notes to agents still
  say worker); Claude's in-process helpers stay "subagents".
- **Subagent** - an agent working in its own git worktree and sandbox.
- **Direct mode** - one agent works in the project's main checkout; its
  changes are reviewed as a diff against a baseline snapshot (ADR 0005).
- **Isolated mode** - an agent works in its own git worktree.
- **Attempt** - one of up to three agents that try the same task, each as
  "One agent, own copy"; the person keeps the best in Reviews
  (`docs/specs/attempts.md`). Off until turned on in Settings > Agents.
- **Schedule** - a prompt that starts a research session or one agent in its
  own copy at set days and times, while Ovra runs (ADR 0017). Off until
  turned on in Settings > Agents.
- **Inbox** - the review queue (Reviews in the UI) where a person keeps or
  discards diffs.
- **Keep / Discard** - what a person does with a review item. The UI never
  says Approve or Reject for reviews; the protocol still names them
  `review.approve` and `review.reject`.
- **Service** - an OS-facing capability behind a trait in `ovra-core`
  (`FsService`, `ProjectStore`, `Opener`), implemented in its own crate.
- **claude CLI** - the user's installed Claude Code; v1 runs each Claude
  session as `claude -p` over stream-json (ADR 0006).
- **Claude Agent SDK** - Claude Code as a library; a possible later runtime
  behind `AgentRuntime` (ADR 0004).
- **ACP** - Agent Client Protocol, how other agents (Codex, Gemini CLI) connect.
- **MCP** - Model Context Protocol, how the IDE exposes tools to agents.
- **Trusted project** - a project whose own Claude configuration (`.claude/`
  settings, hooks, agents, commands, skills) the user let load; untrusted
  projects run `claude` with `--setting-sources user` (ADR 0006).
- **Language server** - a process that answers editor questions about one
  language (LSP); runs only for trusted projects, in the sandbox (ADR 0007).

## Words in the UI

One name per idea on screen (owner's UI/UX direction, 2026-11-29). The terms
above are for code and docs; the person sees these. When a screen needs a
word for one of these ideas, it uses the left column and never the right.
`tests/e2e/specs/words.spec.ts` reads this table and fails when a retired
word is visible on the screens it opens, and when a screen grows past its
word budget.

| Say                                 | Not (retired in the UI)                                                   |
| ----------------------------------- | ------------------------------------------------------------------------- |
| Claude (the one doing the work)     | `worker`, `workers`, `subagent`                                           |
| task (the unit of work)             | `session`, `sessions`                                                     |
| Separate copy                       | `worktree`, `own copy`                                                    |
| In this folder                      | `One agent, here`, direct mode                                            |
| Split among agents                  | `Plan and split`                                                          |
| Research                            | `Research session`                                                        |
| Working                             | In progress                                                               |
| Needs you                           | `Needs approval`, `Waiting on you`, `Approvals (1 waiting)`               |
| Ready (long form: Ready for review) | `Waiting for review`, `Asked for review`, `Ask for review`, `1 to review` |
| Done                                | Finished, Completed                                                       |
| Failed                              | Error, as a task state                                                    |
| Allow / Deny                        | `Allow once`, Approve                                                     |
| Keep changes / Discard…             | Approve, Reject, Accept                                                   |
| Undo these changes (In this folder) | Discard, for changes already in the person's folder                       |
| Send after this step                | `Send later`, Queue                                                       |
| Stop (this step), End task, Archive | `Close task`                                                              |
| Last step / All changes (Changes)   | `Last turn`, `This turn`                                                  |
| Review (changes only)               | `Review and trust`, Review for settings (say Check)                       |
| Safety                              | Trust, Rules and Network as three places to look                          |
| Create a file / Run a command       | `MultiEdit`, `NotebookEdit` and other tool names as text                  |

Words in backticks are checked on screen (whole words, matching case);
the others are a rule for writers, since the same letters are fine
elsewhere ("Approve" is a protocol name, "Error" a message heading).

Status is always a glyph and one of the five words, from
`ui/src/kit/status.ts`: Working, Needs you, Ready, Done, Failed. Buttons
are one of four styles from `ui/src/kit/buttons.css`
(`docs/design/components.md`).

Say each thing once on a screen. The title bar's "N needs you" is the one
count of what waits for the person: section headings, the Agents header's
warning and the line to other tasks' requests carry no number, and a row
does not repeat its section's word. A request card in its own task says
"No sandbox" beside its title, so the task header's sandbox line gives way
while the card is there.

Less is the default (CLAUDE.md, "Minimalism first"). A screen does not
show a default (the model when none was chosen, "From your message"), a
wait shorter than an hour, a shortcut outside its tooltip, a line that
explains what the button beside it says, a subtitle under a row whose name
is enough, or an empty section. A part of a task says its state only when
it waits for you or differs from its task's.

### Words of the board (redesign)

The list window (ADR 0020, `docs/specs/redesign-list.md`), the only window
since 2026-12-02, uses these words where they differ from the table above.
Nothing in the right column here is in backticks: the words test does not
check it yet. Merging the two tables is a follow-up.

| Say                                                                                                | Not (on the board)                                                 |
| -------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| board (the home: Needs you, Working, Finished)                                                     | Tasks view, task list; the agents' task board (ADR 0012) is not it |
| card (a task on the board)                                                                         | row, item                                                          |
| sheet (what opens over the board)                                                                  | panel, view, tab, dock                                             |
| Needs you (the first column, the one list and count, ADR 0022)                                     | Reviews, Inbox, Approvals as places                                |
| Working (status)                                                                                   | In progress, Running                                               |
| Working in background (status: work it left in the background runs)                                | Kept, Done, Running in background                                  |
| Asks you (status)                                                                                  | Needs you as a status, Question                                    |
| Wants approval (status)                                                                            | Needs approval, Needs you as a status                              |
| Ready for review (status)                                                                          | Ready, Done as a status                                            |
| Check failed (status)                                                                              | Failed, for a check that failed before review                      |
| Setup failed (status: an agent's copy could not be set up)                                         | Stopped, Failed                                                    |
| Kept (status)                                                                                      | Done, Approved, Merged                                             |
| Discarded (status)                                                                                 | Rejected, Done                                                     |
| Nothing to review (status: finished its turn with nothing to review; it may have committed itself) | No changes (false once it committed), Done, Stopped                |
| Stopped (status: stopped by the person, or failed)                                                 | Failed, Ended, Interrupted                                         |
| Queued (status)                                                                                    | Waiting, Pending                                                   |
| Waits for your plan (status: the plan's usage limit, until it resets)                              | Rate limited, Paused, Failed                                       |
| Tries again soon (status: the service was busy; Ovra tries the turn again by itself)               | Retrying, Overloaded, Failed                                       |
| Ask first (access level)                                                                           | Ask me first                                                       |
| Edit files (access level; only with a sandbox, Sandbox levels)                                     | Ask before commands                                                |
| Work alone (access level; only with a sandbox, Sandbox levels)                                     | Work on its own, quiet mode                                        |
| Auto (access level, ADR 0032: Claude's auto mode decides)                                          | Smart mode, Auto mode, `Full access`                               |
| Bypass (access level, ADR 0024; red in the task's header)                                          | Bypass permissions, YOLO, Dangerous mode                           |
| Access (the Settings group, the chip: "Access: Auto")                                              | Safety, Rules; a bare level name on the chip                       |
| One agent, In my folder (how it runs)                                                              | "alone", "asks": those words belong to the access levels           |
| No sandbox; Ovra cannot limit what a command does once it runs                                     | contain, Not contained, Nothing contains                           |
| Keys, pushes and Ovra's own settings still ask (`ALWAYS_ASKS` in Settings > Access)                | Asks only about 3 things                                           |
| Push, Pull (git's own words, owner 2026-12-10; "1 to push", "2 to pull" beside the branch)         | Upload, Get, Send, Sync                                            |

Access and sandbox sentences (`ui/src/access/words.ts`, the approval box)
are read at the moment of a decision, also by people with B1 English: one
idea per sentence, the subject first, common verbs, and the reach said
whole (which project, which tasks, running ones or not). A change to them is
security wording and goes past the reviewer agent.

On the board, status is a glyph and one of the words above (a starting
task says Starting until it works); "Done" is not a status there.
