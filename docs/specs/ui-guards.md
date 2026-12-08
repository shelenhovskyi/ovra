# Guards for agents' steps on a screen

Status: built 2026-12-08. The owner said yes to three guards after a
colleague's plain agent, driving a mail app with a UI script it wrote,
missed one step, went on, pressed "Delete unsent" and confirmed it: 98
local drafts were gone. None of the guards asks the person anything, at
any level (Auto and Bypass included).

## 1. A script stops at its first failed step on a screen

In `run_code` (`docs/specs/code-mode.md`), once a step on a screen fails
(a `browser_*`, `simulator_*` or `desktop_*` tool that acts: a click, a
tap, typing, a key, a wait for text, a navigation, a launch), every later
step on a screen in the same script is refused before it runs, also when
the script caught the error and went on: "not run: <tool> failed earlier
in this script, so its later steps on the screen stop there. Look at the
screen first (a screenshot or snapshot), then go on". Tools that only
look (snapshots, screenshots, `simulator_ui`, logs, console, network,
audits) still run, so the script can show what went wrong. Other tools
(files, databases, logs) are not affected, and the next script starts
afresh. A direct call needs no such guard: the agent reads each answer
before its next step.

## 2. A control that deletes is pressed only under its own name

`simulator_tap`, `browser_click` and `browser_tap` take `expect`, the
label of the control the agent means to press. Before the press Ovra
reads the label of what is really there (AXe's element at the point; the
snapshot's name of the ref). When that label looks like one that deletes
or clears (Delete, Remove, Erase, Clear, Discard, Wipe, Reset, Destroy,
Purge, Trash, Uninstall and their German, French, Spanish, Italian,
Portuguese, Ukrainian and Russian stems, word by word), the press happens
only when `expect` is that label (case, spaces and punctuation aside).
Otherwise nothing is pressed and the agent hears why: the label it would
have pressed, and to look again. A tap meant for one draft's "Delete"
that lands on "Delete unsent" is refused; a confirm button in a
destructive alert needs its own name too. Any other control is pressed
as before, with or without `expect`.

Where the label cannot be read (AXe fails, a stale ref), the press goes
on as before: the step itself fails in most such cases. The check reads
the screen right before the press (on the simulator under the device's
lock), so a screen that changes in between
(an animation) can still slip through.

## 3. An app's data is copied before an agent's run

Before a session's first `simulator_launch` of an app on a device, Ovra
copies the app's data container (`simctl get_app_container <device>
<bundle> data`) into its data folder, `simulator-data/<device>/<bundle>/
<time>-run/data`, with `cp -c` (clones on APFS, so it costs little room).
Once a run per app and device; an app with no data yet (a first install)
is copied at its next launch. The newest three copies per app and device
are kept.

The Simulator tab shows one quiet line for the newest copy made in the
last 12 hours: "<bundle> data from 14:02", **Restore**, ×. Restore ends
the app, copies what it holds now (`<time>-undo`, "What the app held
before the last Restore"), empties the container and copies the saved
data in. The line then offers that copy, so a restore is undone the same
way. Requests: `simulator.saved {device}`, `simulator.restore {device,
bundle, id}`.

## Not now

- Other ways to press a control that deletes: `desktop_click`, Enter
  through `browser_press_key` or `browser_type` with `submit`, Return
  through `simulator_key` on an alert, `browser_eval`. A script's first
  failed step still stops them (guard 1).

- An agent tool to restore the copy: the person presses Restore.
- Copies before taps in an app the agent did not launch (one the person
  opened): only `simulator_launch` copies.
- Desktop apps and pages: a page's data lives on its server, and desktop
  apps' data has no one known place.
