# Settings requests: changing settings through the chat

Status: step A, 2026-12-04. The owner asked for it ("the Coordinator and
the others send requests to change access settings and so on, so the chat
alone works without going into settings; the app controls it: the agent
throws a request, we handle it"), and the Coordinator assigned it after the
owner picked model B of the permission rethink. Agreements (step B) and the
IDE, extension and MCP keys (step C) build on this card later.

## What it does

1. **The agent only asks.** A new IDE tool, `request_settings_change`,
   takes a list of changes and one line on why. Every agent with Ovra's
   tools may call it. It returns at once with a question id, as `ask`
   does; the person's answer comes as a board entry later.
2. **An allowlist by type.** A change is a `SettingsChange`, a closed enum
   (`protocol/board.rs`): a key with a typed value. Step A's keys:
   - `task_access {level}`: the asking task's access level;
   - `new_tasks_access {level}`: the project's level for new tasks, never
     Full access or Bypass (those stay a press in Settings);
   - `rule {rule}`: a rule added to the project's rules (`from_approval`
     and `added_ms` are the core's, never the agent's). Never a rule for
     keys, folders, pushes or task starts, and never an `auto` rule
     without a match (a whole tool at once): those stay in Settings;
   - `site {host}`: a host for the project's network list, as that list
     keeps it, and never one where anyone can receive data (such as
     github.com): those stay in Settings with their warning;
   - `model {model}`, `effort {effort}`: the asking task's model and effort;
   - `agent_limit {limit}`: how many agents work at once (1 to 8);
   - `server {server}`: a dev server added to the project's
     `.ovra/servers.json` (owner, 2026-12-04: "the agent drafts it, the
     person adds it with one press"). It is checked as the file is, and
     never carries `env`. The card shows the command in red: Ovra runs it
     each time the server starts. Apply appends it to the main checkout's
     file as the Servers form does; a worker's worktree also has the
     definitions of the main checkout that its own file does not name
     (by name or port), so the asking part can start it at once;
   - `personal_skill {name, text}`: a skill saved in the person's own
     Claude folder, `skills/<name>/SKILL.md` of the project's account
     (owner, 2026-12-10: "not only Home, any agent may make one"). Agents
     never write that folder (it is agent state every sandbox and full
     access keep): the agent drafts the whole file and the person saves
     it with one press, as the Personal level of Skills and instructions
     does (`catalog.write_personal`), only as a new skill: one already
     there is never replaced from a card, so an agent cannot change a
     skill the person wrote. The name is what Claude loads (lowercase
     letters, digits, dashes, at most 64). The text is at most 32,000
     bytes; its header holds only one-line `name` (the skill's own) and
     `description`, so it grants no tools, runs no hooks and picks no
     model; it runs no command as it loads (no inline or fenced `!`
     command); it keeps no long blank runs that could push text out of the
     card's view; and it is plain but for new lines, tabs and a variation
     selector after an emoji (no other blank characters). The
     card says the risk (Claude loads it in every project, outside Ovra
     too) and shows the whole text, open, under **Skill text**. Never in
     an agreement, never from the phone (it cannot reach `catalog.*`).
     The Home and group Coordinators hand such an ask to a project; a
     project's Coordinator starts a task for it;
   - `folder {path, write}`: a folder beyond the task's boundary
     (`agents.grant`). Only Ovra asks for one, when the sandbox kept a
     command out of it (`task-boundary.md`, "Crossing the boundary"); the
     tool refuses it. A written folder is said in red.
     Anything else does not parse, and the tool says so. Keys and secrets,
     deleting data and pairing a phone are never keys. No text the card
     shows may carry a character that hides or reorders what the person
     reads. The rule and site values are not closed objects: unknown
     fields inside them are ignored, as in Settings.
3. **A question that only the person answers.** The request is a question
   to the person on the task's board, `must_answer`, with the changes in
   its `settings`. It waits in Needs you like any question; Ovra never
   takes a recommendation for it, and no rule of the project answers it.
   One exception changes nothing (owner, 2026-12-05): a request for sites
   alone from a session that runs at Bypass outside the sandbox (Claude,
   not in a terminal or research, not on a remote machine) reaches every
   site already, so Ovra answers it at once with "Not needed: ..." and no
   card shows; the network list stays as it was.
4. **The card.** Where the question shows (the task's conversation, the
   Coordinator's), each change is one line in Settings' words ("Access:
   Edit files → Work alone"). A change that loosens security (a looser
   level, an `auto` rule, a site) is red and shows the risk sentence
   Settings shows for it. Buttons: "Apply" and "Not now"; the reply field
   under it stays, so the person can answer in words instead.
5. **Ovra applies it, as the person.** "Apply" calls the same methods
   Settings calls (`agents.set_access`, `policy.set`, `netproxy.*`,
   `agents.set_level`, `agents.set_limit`, and for a server the Servers
   form's `fs.write_file`), each logged as the person's as
   today, and then answers the question "Applied: ..." with the lines. A
   refusal stops there and shows on the card; nothing after it is applied.
   "Not now" answers "Not applied." The agent learns only from the answer,
   and the tool's description says only Ovra's "Applied:" means a change
   was made.
6. **The phone** shows it as a question it may answer in words only; it
   cannot apply.

## Tests

Core: the tool writes a `must_answer` question with the changes; a key out
of range, a forbidden level, rule or host is refused (take-recommended and
the project's rules leave any `must_answer` question, tested once for all).
MCP: the tool's arguments and reply. UI: the card's lines and red
loosenings; Apply calls the methods in order and answers; a refusal stops
and shows; Not now answers. These cover the flow at the lowest level, so
there is no e2e test for it.
