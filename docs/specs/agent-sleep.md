# Agents that wait long give their process back

Status: approved by the owner on 2026-12-09 (item 1 of the size and speed
list, after research on token cost and answer quality). Technical decisions
below are the implementer's.

## Goal

Each idle agent keeps its `claude` process alive, about 110 MB of memory
each, for as long as its task is kept. A person who keeps many finished
tasks around keeps gigabytes in processes that nobody talks to. An agent
that waited long for its next message ends its process, and its next
message starts a new one in the same conversation.

## Cost and quality

- **Tokens:** Claude's prompt cache lives 5 minutes (one hour at most). A
  live process does not keep it warm, so after an hour the next message
  reads the whole conversation again either way. Starting again with
  `--resume` costs the same tokens.
- **Quality:** the conversation is the same one. What a new start changes
  is the system prompt's date and git status, which are newer (better), and
  the project's MCP servers, which start again.
- **Time:** the next message waits for the process to start, 1 to 3 s.

## When

A session sleeps when, for at least `AFTER_MS` (one hour) it has been:

- idle, not stopping, with a process and the agent's conversation id;
- a Claude session through Ovra, not in a terminal;
- without background work, Ovra's long runs, queued messages, a side
  question, pending permission requests, a wait for the plan's limit, a
  deferred idle or a relaunch under way;
- without browser pages, agent terminals or a debugger, which end with
  the process.

The schedules clock (every 30 s) checks.

## What others see

Nothing. The session stays Idle; no Stopped status is sent, so its task
does not hear of a stop and its parts go on. Its netproxy stops and grants
on it are forgotten; its dev servers stay.

## Waking

The next message (the person's, its lead's, Ovra's notes, news on its
board) starts it again with `--resume`, as `agents.resume` does, but the
session keeps its agent place, its baseline and its review. Clients see
Starting, then the turn. A message while the process is ending is kept and
starts it once the end is reported; messages while it starts wait in its
queue. News for an empty board does not wake it. A new access level that
waited for another launch is taken by the wake, with the relaunch note.

A start that fails sets the session Failed with the reason; the words wait
in its queue for Continue. A stop of a sleeping session stops it as any
other.
