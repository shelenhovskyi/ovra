# Simulator in the side panel

Status: MVP (2026-12-03). Decision: ADR 0023. The owner asked for a
simulator tab like Claude's Mac app has, with agent tools in the first
version.

## What the person sees

- A Simulator tab (phone icon) after Preview, on a Mac with Xcode, for a
  project that looks like a mobile app or while a simulator runs. Anywhere
  else the tab does not exist.
- No simulator running: the list of installed iPhone and iPad simulators
  and a Start button on each (the last used first).
- One running: its screen, fitted to the tab and refreshed while the tab
  shows. Click taps, drag swipes, typing goes to the simulator while the
  screen has the focus (Enter too), Home and Stop under the screen.
- Without AXe: the screen still shows; one line says taps need AXe
  (`brew install cameroncooke/axe/axe`).
- Same in the task's and the project's scope: there is one simulator.

## Protocol (`simulator.*`)

- `simulator.status {project?}` -> `simulator.status {available, touch,
  mobile, devices[{id, name, runtime, booted}]}`.
- `simulator.boot {device}` -> ok; `simulator.shutdown {device}` -> ok.
- `simulator.screen {device}` -> `simulator.screen {png, width, height}`
  (`png` base64; pixels).
- `simulator.input {device, input}` -> ok; `input` is `tap {x, y}`,
  `swipe {from_x, from_y, to_x, to_y}`, `text {text}` or `home`. Positions
  are ten-thousandths of the screen's width and height (0..=10000).

Not for the phone companion.

## Agent tools

`simulator_list`, `simulator_boot`, `simulator_screenshot`, `simulator_tap`,
`simulator_swipe`, `simulator_type`, `simulator_home` (ADR 0023 for the
limits). Taps are in pixels of the agent's latest screenshot of the device.

## Later

- Agent tools to install and launch the built app (`simctl install`,
  `launch`); today the agent does that with `xcrun` in its own shell.
- Android emulators behind the same trait.
- Faster frames (`simctl io recordVideo` to a stream) if polling is slow.
- Shut down simulators Ovra booted when the project closes.
- Backspace and other keys (AXe `key`).

## Owner checks on a Mac

See the list in the thread; the crate's real paths run only on macOS.
