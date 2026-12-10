# Computer limits

Status: approved by the owner on 2026-12-08 (variant "A + C" of the
prototype page, `/mnt/project-files/ovra/computer-limits-2026-12-08/`).
Builds on `agent-resources.md` and `coordinator-setup.md` §5.

## Why

On 2026-12-08 the owner's Mac (24 GB) lagged until even sound stuttered.
The cause was memory, not CPU: swap was 18-19 GB of 20, three simulators
held about 7.8 GB, agents 1.4 GB, Ovra 84 MB. Ovra did not notice, for
three reasons. Its agent cap counted one project at a time, so three
projects ran nine agents. Its memory check read only free memory, never
swap. And builds and simulators were not counted at all.

## What the person sees

- **Settings > Computer**, a pane in the first group for the whole app. It
  shows the level (Light, Balanced, Most of it, Custom) and one row for
  each place: Agents at once (all projects), Builds at once, Simulators, a
  "Wait when memory is short" switch, and "Turn off idle simulators"
  (after 2/5/15/30 min, or Never). Changing a number sets Custom. The
  Coordinator page's Computer row opens this pane, so it is no longer a
  setting of its own there.
- **A word in the top bar, only under load**, right after "N running".
  "Memory short" appears after 60 s of memory pressure and "Computer busy"
  after 2 min of busy CPU. A quiet "N wait" appears when something has
  waited for a place for over 1 min with no load. Each goes away after
  2 min of calm. The word shows whether or not Resource usage is on,
  because it is a moment that matters, not a standing number. Pressing it
  opens a popover: what takes the memory (simulators, agents, everything
  else, swap), what waits, **Turn off idle simulators** (only ones agents
  started) and **Change limits…**, which opens the pane.
- **A wait in a task**: the agent row's second line says "Waits for a
  simulator · 2nd" or "Waits for a build place". The held command shows in
  the conversation as a quiet running step. Nothing is warm, and nothing
  asks.

## Levels

|                              | Light              | Balanced (default) | Most of it |
| ---------------------------- | ------------------ | ------------------ | ---------- |
| Agents at once, all projects | 2                  | fits the computer  | fits it    |
| Builds at once               | 1                  | 2                  | 3          |
| Simulators                   | 1                  | 2                  | 3          |
| Memory short at              | warn, or swap 25 % | warn, or swap 50 % | critical   |
| Idle simulator off after     | 2 min              | 5 min              | 15 min     |

Agents at once follow `orchestration/slots.rs` `default_limit`: Balanced
gives two cores and 4 GiB per agent (at least 3), Most one core and 2 GiB
(at least 6), at most 8; the number is for all projects together.

The free-memory and CPU thresholds of `coordinator-setup.md` §5 stay.
"Memory short" is any of three signals: free memory under the level's
share, macOS's pressure level (`kern.memorystatus_vm_pressure_level`:
1 normal, 2 warn, 4 critical) at the level's mark, or swap in use over the
level's share of swap total while swap still grows (256 MiB within the
sampling window): macOS keeps old swapped pages, so swap alone says
nothing. Where the system has no pressure level (Linux, Windows), only
free memory and swap count.

Free memory on macOS is the total less what is used (wired, app memory
and the compressor), not `sysinfo`'s figure, which counts active pages as
free. Each booted iOS simulator, whoever started it, counts as
at least 6 GiB: what its resident memory reads below that is taken off
free memory, since its swapped and compressed pages come back. The Computer
popover's Free is this same room, so it agrees with the word.

## Places and queues

A place is one of three kinds: agents, builds and devices. Each kind has
one cap for the whole app, and its queue is oldest first.

- **Agents.** As today, but counted over every project. Coordinators,
  research sessions and idle agents still don't take a place. When a place
  frees, the project where it freed starts its oldest queued worker first,
  then the other projects get their turn.
- **Builds.** A Bash call whose command runs `xcodebuild` (except
  `-list`/`-showsdks`/`-version`), `gradle`/`gradlew` (`assemble`,
  `build`, `test`, `bundle`, `install`), `swift build`/`swift test`,
  `cargo build`/`cargo test`/`cargo nextest`, `flutter build`/`flutter
  test`, or `pod install` takes one. So does such a command run with
  `run_long` or `profile_run`: it waits as a shell call would (after it was asked about,
  as its own call is), and holds its place until the run ends, past its
  turn and its agent's process.
- **Devices.** A booted simulator or emulator takes one, whoever booted it
  (`simctl list` counts ones booted outside Ovra too). A Bash call that
  boots one (`simctl boot`, `xcodebuild test` with a simulator
  destination, `flutter run`, `emulator -avd`) and `simulator_boot` wait
  for one. **All agents of one task share one device.** The first agent
  that boots one leases it for its task, and the task's other agents use
  it without waiting.

**How a call waits.** A hook cannot hold a call: the CLI awaits it
inline and times hook callbacks out. So a call that needs a place it can't
get is turned back at `PreToolUse` with words that say what it waits for,
its place in line, not to run it another way, and to do other work or end
its turn. When a place frees, Ovra keeps it for the first waiter for 3
minutes and tells that agent with an Ovra note to run the command again.
The place is let go when the call's result comes, when the turn or session
ends. A simulator a Bash call started (seen by comparing running
simulators before and after) is the agents' as if `simulator_boot` started
it. A project whose agents already run a simulator boots without taking
another place. A person's own command (`!`, Terminal) never waits.

**When memory is short** (and "Wait when memory is short" is on), new
agents, builds and boots wait even when a place is free, as queued workers
do today. Running work is never stopped.

## On battery

Owner, 2026-12-09 (idea 23), opt-in: **Fewer agents on battery** in
Settings > Computer, off by default. On, it shows "Agents at once on
battery" (2 at first, 1 to 8) and **Builds wait on battery** (on). While
the computer runs on battery, the agents' cap is the lower of the two
numbers and, with builds waiting, a build is turned back at `PreToolUse`
saying it waits for mains power. Running agents and builds go on. Back on
mains power, queued workers start and waiting builds are told, as when a
place frees. The core reads a `PowerSource` (`ovra-power`: `pmset -g
batt` on macOS, `/sys/class/power_supply` on Linux, none yet on Windows)
once a minute, and only while the setting is on. `Limits.battery_agents`
(absent while off), `Limits.battery_builds_wait`; `SetLimits` takes
`battery_agents` (`0` turns it off) and `battery_builds_wait`.

## Simulators

- A simulator an agent booted is shut down after the level's idle time
  with no agent call to it, no frames shown in the tab and no build or
  boot of its project holding a place. One the person started stays on.
- AXe helpers of a device that is no longer booted are stopped at the next
  `find`.

## The project's simulators

Owner, 2026-12-08: agents made a fresh simulator (`simctl create`) for each
check and deleted it after, paying a boot each time and losing the
person's sign-ins. Now:

Owner, 2026-12-09: a project may run a simulator pool of its own (a
script that leases one per checkout), and Ovra does not impose its rules
on it. Ovra sees and counts running simulators, never makes or deletes
one itself, and turns off only ones agents started. Steering agents
below is a switch in Settings > Computer, "Agents reuse these and never
delete one", off by default.

- Simulators a project's agents started or made are the project's own
  (kept in the agent settings, `sim_pool`). `simctl create`/`clone` is
  turned back with the name and id of the project's own one to boot
  instead; with none, it runs and what it made joins the pool.
- `simctl delete` and `simctl erase` by agents are always turned back:
  shut it down instead. `simctl delete unavailable` runs. This steers
  agents; it is no security boundary (`sh -c`, the `simctl` binary
  itself or `--set` get past it).
- After one of them stops, Ovra measures its data folder
  (`~/Library/Developer/CoreSimulator/Devices/<udid>/data`, `du -sk`).
  Over 10 GB, or unused for 30 days, it has grown: the top bar shows
  "iPhone 17 grew to 12 GB" with Clean beside it (`simctl erase`). Owner,
  2026-12-08: not by itself by default; "Clean grown simulators by
  themselves" in Settings > Computer (off) erases grown ones that don't
  run and that an agent made: one an agent only started may be the
  person's own and is only offered. Settings > Computer lists them all with Clean.
- No role line for it (the worker prompt budget is full): the refusal words teach it at the moment it matters.

## Protocol

New domain `computer.*` (`protocol/computer.rs`,
`ui/src/lib/protocol/computer.ts`):

- `computer.get -> Limits`: `level`, `custom`, `agents`, `builds`,
  `devices` (each `{limit, default, min, max}`), `memory_guard`,
  `idle_off_min` (`0` = never).
- `computer.set {level?, agents?, builds?, devices?, memory_guard?,
  idle_off_min?} -> Limits`.
- `computer.load -> Load`: `state` (`calm` | `memory_short` | `busy`),
  `since_ms`, `waiting` (per kind), `memory` (simulators, agents, rest,
  swap used and total).
- Events `computer.changed(Limits)` and `computer.load(Load)`.
- `computer.idle_devices_off -> {stopped}`: the popover's button.
- `computer.devices -> [PoolDevice]` and `computer.clean_device {device}
  -> [PoolDevice]`; event `computer.devices`. `Limits.auto_clean`,
  `SetLimits.auto_clean`.

`agents.set_limit` and `team.set_computer` stay and write the same
settings.

## Tests

Core: agents counted across projects, the queue moving to another project,
build and device places turned back at `PreToolUse`, kept for the first
waiter and freed after, a project's own simulator shared and reused,
create/delete refused, idle shutdown with a fake clock, the
judge reading pressure and swap, the load word's 60 s / 2 min / calm
timing. UI: pane states, Custom after a change, top-bar word appearing
and going away, the popover's buttons. e2e: Settings > Computer, and the
word with the fake monitor under pressure.
