# Tasks in other projects

> Amended by ADR 0042 (one task graph, run by a scheduler, and a living spec
> per task).

Status: built (2026-12-04); folders not yet in Ovra, Bypass, report back
and listing under the asking task added 2026-12-07. Owner's ask: an agent in `equip_iOS` was told
"add the row to strings.csv in product-docs" and answered that it could
not, asking the owner to start a task there or paste the row by hand. The
owner: "show a request and start it on the request, or, if I allow it,
start tasks in particular projects without asking".

## Why it happened

A task works in its own copy of its project, and the lead's role file told
it to send work in another repository back to the person. It had no way
to start that work itself.

## What Ovra does

1. **The tool.** `start_task {project, task, summary}` (Ovra's MCP tools, every
   role). `project` is another project of the person's list, by its name
   or folder name in any case; the task's own project, an unknown name
   (the refusal lists the person's other projects, at most 20) or a name
   two projects share are refused. `task` is the new agent's whole prompt,
   at most 20 000 bytes, without control or text-direction characters.
   `summary` is a sentence or two in the person's language, at most 600
   characters, under the same rule: what the task will change and why.
2. **The card.** Unless a rule decides, the person gets an approval card:
   "Wants to start a task in product-docs", the summary in plain text
   (without one, the prompt's first line), the level it works at, the
   prompt folded under "Show brief", word for word in the UI font (not
   rendered: Markdown would hide link targets and reference lines), Allow, Deny and
   "Always allow tasks in product-docs" (owner, 2026-12-10: the whole
   brief in mono did not say what the task would do). The call waits for the answer,
   like `push`. A denial's words go back to the agent.
3. **The rule.** "Always allow" saves `StartTask(<that project's folder>)`
   `auto` in the asking project's policy, shown and removed in Settings >
   Access > Rules. `deny` wins, then `ask`, then `auto`; a deny without a
   match refuses every project. Unlike other `auto` rules it counts
   without a sandbox: nothing runs outside a copy, and the person keeps
   or discards the result. A rule starts at most two tasks for one
   session, and never for a session a `start_task` made: past that the
   card comes back. A session planning first is refused. A refusal by a
   rule does not name the rule; the audit log does.
4. **The task.** One agent in its own copy of that project (a solo task,
   with that project's account and the asking task's level, item 9),
   started as if the person started it there: same queue and agent limit, same review and
   Keep. Its first message is the agent's prompt, then Ovra's note of
   which project's agent started it and whether the person or their rule
   allowed it, and is marked as an agent's words, never the person's.
5. **Instructions.** The lead's and the worker's role files say to use
   `start_task` for a change in another of the person's projects instead
   of asking them to do it by hand. A task still never writes outside its
   copy.

## A repository Ovra does not list (2026-12-07)

The owner's ask: a lead found the backend at
`/Users/…/tgym/backend` but asked the person to open it in Ovra by hand,
then the backend task's findings never came back to the lead. Owner:
"this really must be redone"; ADR 0027 says every manual step is a bug.

6. **A folder by its path.** `project` may be a folder's full path. A path
   that is a listed project's folder is that project. Any other folder
   becomes a project on the person's Allow, as if they opened it
   (`projects.add`: it must be a folder, its real place is read), and the
   task starts there. The card reads "Open backend and start a task
   there" (`new_project: true` in its input). Refused without a card: a
   relative path or one with `..`, hidden characters, the whole disk, a
   home folder (`/Users/me`, `/home/me`) or a folder at the top of the
   disk, a folder of keys or logins, a git folder, Ovra's data, a task's
   copy (`.ovra-copies`), and a folder in or around the asking task's
   project or another listed project (in any case on macOS and Windows),
   and a worktree (`git worktree add`) of the asking task's or another
   listed project's repository: it is that project, which the agent names
   instead, never a second one (2026-12-11: a lead's worktrees `-v3` and
   `-2x` stayed listed after it removed their folders).
   After the Allow, a folder whose real place differs from the path asked
   for (a link) is refused and the same checks run on its real place; a
   project opened for a start that then fails (not a git repository) is
   taken out of the list again. "Always allow" saves
   `StartTask(<that path>)` as before.
7. **Bypass.** At Bypass, on this computer, the start runs without a card
   (ADR 0024: only deny rules refuse; the owner chose it for `start_task`
   on 2026-12-07), within the same two-per-session limit as a rule; past
   it the card comes back.
8. **Report back.** Unless the agent passes `separate: true`, the asking
   session reads the started task's agent's last answer (at most 8 000
   bytes, as that agent's words) once, when that agent's turn first ends,
   fails or stops: as its next message, which wakes an idle lead. An
   asking session that ended is never resumed for it. Meanwhile the
   asking task counts as working in the list (no decision bar). Roles tell the new task's
   prompt to say what to send back.
9. **The asking task's level.** The new task runs at the access level of
   the session that started it, so it asks no other questions than the
   task the person started, but never above Auto (the default for new
   projects) nor above the level its own project gives new tasks: a
   project the person set to Ask first keeps asking, checked again after
   the Allow. An asking session with no level gives its project's, at
   most Auto. The card names the level; after it, the level can only
   drop. Full access and Bypass never cross to another repository by
   themselves, nor from a phone's Allow.
   Its questions and approvals also show on the asking project's
   Coordinator page.
10. **Listed under the asking task.** Unless `separate`, the task carries
    `serves {project, task}`: the list draws it under the task that started
    it, in that project's block, with its project's name, not in its own
    project's block. A `separate` task is that project's own, listed there
    as before, and reports nothing back. It is listed there whether or not
    its own project is a block of the window: an agent may open a folder
    the person never opened (2026-12-11, owner: "I can't see it or get to
    it"), so the window reads such a project's tasks by itself
    (`ui/src/list/served.svelte.ts`). The step that started it in the
    asking conversation carries a line naming the task that opens it in its
    project: `start_task`'s answer starts with `{"agent_id": ...}`, as
    `spawn_agent`'s does.

## Not in this

The other project's Coordinator does not list such a task as one of its
own; that can come later, as can starting such a task again (Start again reads the
person's first message) and keeping the rule limits across restarts.
Changes across repositories in one review stay ADR 0018's linked
repositories.
