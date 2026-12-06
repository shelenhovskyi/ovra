# Agent sees what you have open

Owner's ask (2026-12-06): a switch right on the message box that lets the
agent see what the person has open: the side panel's tab, the open file,
and even the selected text, as IDE agents get the "current file".

## Behaviour

- An eye button on the task's reply box and the Coordinator's box. Off: a
  quiet crossed eye. On: an accent pill naming what goes, such as
  `Cache.swift · selected lines 13–14` (tooltip: tab, path, lines on
  screen, cursor, selection); a press turns it off. One switch for every
  box, kept in `localStorage` (`ovra.sees`), off by default.
- Each message carries one `view` context item (`ContextWhat::View`): tab,
  path, first and last line on screen, cursor line, selected lines and the
  selected text (at most 4 KiB). A reply to a task carries it only when it
  changed since the last message to that task; an unchanged selection goes
  as its lines only ("as before"). A new task always gets it whole.
- Sources (`ui/src/code/open-view.ts`): the side's tab when open; the
  project's Code file (`workspace.openPath`) when the Code is on screen, or
  the task's Code tab file; the editor's own state in edit mode, otherwise
  the viewer's `data-line` rows and the page's last selection inside the
  side (kept when focus moves to the box).

## Safety

- Same rules as `@` items: the path must be inside the project, names are
  escaped, the selected text goes inside `untrusted`, and the note says it
  may have nothing to do with the message.
- Nobody chose to send it, so nothing asks: a file name that may hold
  secrets drops the path and the text (tab only), a selection that may
  hold one drops the text, a path the core refuses leaves the tab only.
- A tab is a short lower-case word; anything else is refused.

## Assumptions

- Global switch rather than per box or per task: the person turns it on
  once and it applies where they type.
- The terminal tab's selection is not read (terminal output has `@` and
  its own Ask agent).
