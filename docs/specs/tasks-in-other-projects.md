# Tasks in other projects

Status: built (2026-12-04). Owner's ask: an agent in `equip_iOS` was told
"add the row to strings.csv in product-docs" and answered that it could
not, asking the owner to start a task there or paste the row by hand. The
owner: "show a request and start it on the request, or, if I allow it,
start tasks in particular projects without asking".

## Why it happened

A task works in its own copy of its project, and the lead's role file told
it to send work in another repository back to the person. It had no way
to start that work itself.

## What Ovra does

1. **The tool.** `start_task {project, task}` (Ovra's MCP tools, every
   role). `project` is another project of the person's list, by its name
   or folder name in any case; the task's own project, an unknown name
   (the refusal lists the person's other projects, at most 20) or a name
   two projects share are refused. `task` is the new agent's whole prompt,
   at most 20 000 bytes, without control or text-direction characters.
2. **The card.** Unless a rule decides, the person gets an approval card:
   "Start a task in product-docs" with the prompt whole, Allow, Deny and
   "Always allow tasks in product-docs". The call waits for the answer,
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
   with that project's default level and account), started as if the
   person started it there: same queue and agent limit, same review and
   Keep. Its first message is the agent's prompt, then Ovra's note of
   which project's agent started it and whether the person or their rule
   allowed it, and is marked as an agent's words, never the person's.
5. **Instructions.** The lead's and the worker's role files say to use
   `start_task` for a change in another of the person's projects instead
   of asking them to do it by hand. A task still never writes outside its
   copy.

## Not in this

The asking task is not told when the new task ends, and the other
project's Coordinator does not list it as one of its own; both can come
later, as can starting such a task again (Start again reads the
person's first message) and keeping the rule limits across restarts.
Changes across repositories in one review stay ADR 0018's linked
repositories.
