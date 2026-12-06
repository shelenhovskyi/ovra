# Second opinion in Reviews

Status: approved 2026-11-29 (owner's pick from the next-task list, item
12). Builds on ADR 0011 (agent providers), ADR 0013 (research sessions) and
"Explain" in Reviews (`ui/src/inbox/explain.svelte.ts`).

## Problem

A worker says it is done; the person reads its diff alone. Another agent,
ideally from another vendor, often spots what the author missed: a broken
edge case, a test that tests nothing, a file it forgot. Today the person
would have to start that agent by hand and paste the diff.

## What the person sees

- Off by default. Settings > Agents: **Second opinion in Reviews** -
  "Another agent reads the changes and lists problems. It changes nothing."
  (`agentPrefs.secondOpinion`, like "Offer several attempts").
- When it is on, an open review item with files shows **Second opinion**
  next to Explain. It asks another vendor's ready agent first (Gemini,
  then Codex, never the one that wrote the change), else a fresh Claude
  session, which reads without the author's context; a small menu picks
  another one.
- The answer is a quiet card under the summary: "Second opinion · Gemini",
  then one line per problem (`high`, `medium` or `low`, the file, the
  line) or "No problems found". A press on a file opens its diff. When
  the item's files change, the card says "on earlier files" and offers
  Ask again.
- The answer is the reviewer's opinion only: it keeps, discards and sends
  nothing. "Send to the agent" on a problem puts its text into the reply
  box; the person edits and sends it. Agent text never reaches the worker
  without a person's press.

## Where it runs and what it may do

The reviewer is a research session (ADR 0013), with two changes.

1. **It reads the item's own folder.** `agents.start` takes `review`, an
   open review item of the same project. The session's work dir is the
   item's workspace (a worker's worktree, read-only, with the main
   repository's git folder read-only, as a worker has it; for a person's
   own session, the main checkout, read-only). It sees the new files whole,
   not only the diff, and nothing a worker did not already see.
2. **Gemini and Codex can be the reviewer**, only with `review` and only
   for a worker's item (a worktree, never the main checkout). This amends
   ADR 0011 ("providers without an enforced policy run only in isolated
   mode"): the session is in an isolated worktree and cannot write it.
   What holds it, since an ACP agent runs some tools without asking:
   - the sandbox shows the work dir read-only and the network is the usual
     netproxy allowlist; on a Mac with its sandbox off it runs without
     one, held by the rest of this list (`docs/specs/auto-level.md`, default 6);
   - its own read-only mode: Gemini starts with `--approval-mode plan`
     (it falls back to its default, which asks, where plan is off or the
     folder is untrusted) and `--allowed-mcp-server-names` set to a name
     no server has, so none of the person's MCP servers load; Codex gets
     its `read-only` session mode;
   - every call it asks about is refused unless its kind is `read`,
     `search` or `think` (`acp:read`, `acp:search`, `acp:think`);
   - a call it reports without asking whose kind is `execute`, `edit`,
     `delete`, `move` or `fetch` ends the session as failed at once:
     "the agent ran a command, which a session that only reads may not;
     Ovra stopped it". Gemini's other unasked kinds (its own to-do list,
     topic lines) go on; Codex may run nothing else unasked, since its MCP
     servers' tools are among them.

- Always `no_web`: the prompt carries an agent's diff. Claude gets
  `Read,Grep,Glob` only. Gemini's built-in web search runs on Google's side
  and cannot be turned off by a flag; its queries go only to the vendor
  that receives the prompt anyway (the residual risk of ADR 0013).
- It takes a research place (cap 2) and stays out of the Agents list, as
  Explain does. It spends the chosen agent's plan; the button's tooltip
  names the agent.

## Not verified with the real agents yet

Checked only against the fake ACP agent and the agents' published code:

- Codex reads by running commands; codex-acp reports parsed reads and
  searches as `read`/`search`, anything else (`git diff`) as `execute`,
  which ends its session. If that happens often, Codex is dropped from the
  offer rather than allowed to run commands.
- Gemini's plan mode may write a plan file of its own without asking
  (`edit`), which would end its session too.

The first real run of each decides; until then a stopped reviewer says so
on the card, and after Dismiss the menu picks another agent.

## Prompt and answer

The UI builds the prompt as Explain does (`explain.ts` budgets: 40 KiB of
diff, files that look secret named only), with the item's summary and
task. It asks for problems only, at most 12, one per line:
`- [high|medium|low] path:line - what is wrong and why`, or the line
`No problems found.` The card reads only lines of that shape, shows them
as plain text cut at 300 characters without hidden characters, and drops
paths that are not among the item's files.

## Protocol

- `agents.start { review: Option<ReviewId> }`: research only; refused for
  another mode, an item that is not open or is in another project.

## Tests

- Core: a research start with `review` runs in the item's worktree,
  read-only with the git folder read; refused for a decided item, another
  project, another mode; Gemini refused without `review` and for a direct
  item; asked `acp:execute`/`acp:edit`/MCP (`acp:other`) refused,
  `acp:read` allowed.
- acp-client (fake ACP agent): research args and mode, an unasked execute
  call ends the session as failed, an unasked `other` call does not.
- UI: the setting hides the button; the agent pick skips the author;
  prompt and answer parsing; stale card; "Send to the agent" fills the
  reply box.
- e2e: second opinion with the fake agent on a worker's item.
