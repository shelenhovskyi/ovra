<script lang="ts">
// The side's Simulator tab (docs/specs/simulator.md, ADR 0023): the running
// iOS simulator's screen, refreshed while the tab shows. A click taps, a drag
// swipes, typing goes in while the screen has the focus. With none running,
// the simulators to start.
import { untrack } from "svelte";
import { decodeFrame } from "../lib/frames";
import {
  type DeviceId,
  SCREEN_SPAN,
  type SimFrame,
  type SimInput,
  type SimulatorStatus,
} from "../lib/protocol/simulator";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { openProjects } from "../shell/open-projects.svelte";
import CrashLine from "./CrashLine.svelte";
import { Finger } from "./finger";
import { gesture, onScreen, pressed, STILL, shownDevice, TEXT_FLUSH, typed } from "./model";
import SavedLine from "./SavedLine.svelte";

let {
  status,
  project,
  task = [],
  onchanged,
}: {
  status: SimulatorStatus;
  project: string | null;
  /** The open task's lead and parts: the simulator they use shows first. */
  task?: readonly string[];
  onchanged: () => void;
} = $props();

/** How the phone takes the pointer and the keys: said by screen readers and in the device name's tooltip. */
const TOUCH_HINT = "Click to tap, drag to swipe, type to enter text";
const uid = $props.id();
const hintId = `${uid}-hint`;
const { transport } = useOvra();
const picked = $derived(shownDevice(status, task));
const device = $derived(picked?.device ?? null);
const projects = openProjects();
/** The other project that holds the shown simulator, by name: shown only when this one has none running. */
const whose = $derived(
  picked?.whose ? (projects.list.find((p) => p.id === picked.whose)?.name ?? "another project") : null,
);
/** The shown simulator's id: a string, so a new status saying the same keeps the screen and its refresh. */
const deviceId = $derived(device?.id ?? null);
/** Whether the project's agents may use the shown simulator (ADR 0023). */
const shared = $derived(!!device && status.shared.includes(device.id));
/** The frame shown, decoded before it shows, so the screen never blanks between frames. */
let screen = $state.raw<ImageBitmap | null>(null);
let error = $state<string | null>(null);
/** Why the screen is not showing; it stays in the stage, not under it. */
let screenError = $state<string | null>(null);
const waiting = $derived(
  screenError
    ? `The screen does not show: ${screenError}. Stop and start the simulator to try again.`
    : "Waiting for the screen",
);
let starting = $state<DeviceId | null>(null);

/**
 * Pause between screenshots when there is no stream (no AXe, or its stream failed): simctl's ~400 ms then sets the
 * frame rate. A stream needs none: the core answers as soon as a new frame comes, so the tab asks again at once.
 */
const EVERY_MS = 30;

/** What went wrong, in the core's words without its error code. */
function message(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

/** Shows `bitmap` in place of the frame before, whose memory goes at once. */
function replace(bitmap: ImageBitmap | null): void {
  screen?.close();
  screen = bitmap;
}

/** Decodes `frame`, then shows it; one that does not decode leaves the last one showing. */
async function show(frame: SimFrame, current: () => boolean): Promise<void> {
  const bitmap = await decodeFrame(frame.image, frame.mime).catch(() => null);
  if (!bitmap) return;
  if (current()) replace(bitmap);
  else bitmap.close();
}

$effect(() => {
  const id = deviceId;
  untrack(() => replace(null));
  screenError = null;
  if (!id) return;
  let stopped = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  /** The frame shown last: the core answers only a newer one, or this again after a while. */
  let after = 0;
  const next = async (): Promise<void> => {
    let streaming = false;
    if (document.visibilityState === "visible") {
      try {
        const frame = (await transport.call({ method: "simulator.frame", params: { device: id, after } })).data;
        if (stopped) return;
        streaming = frame.seq > 0;
        if (!streaming || frame.seq !== after) await show(frame, () => !stopped);
        after = frame.seq;
        screenError = null;
      } catch (err) {
        if (stopped) return;
        screenError = message(err);
      }
    }
    if (!stopped) timer = setTimeout(() => void next(), streaming ? 0 : EVERY_MS);
  };
  void next();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
});

async function start(id: DeviceId): Promise<void> {
  starting = id;
  error = null;
  try {
    await transport.call({ method: "simulator.boot", params: project ? { device: id, project } : { device: id } });
    onchanged();
  } catch (err) {
    error = message(err);
  } finally {
    starting = null;
  }
}

async function stop(id: DeviceId): Promise<void> {
  error = null;
  try {
    await transport.call({ method: "simulator.shutdown", params: { device: id } });
    onchanged();
  } catch (err) {
    error = message(err);
  }
}

async function openWindow(id: DeviceId): Promise<void> {
  error = null;
  try {
    await transport.call({ method: "simulator.window", params: { device: id } });
  } catch (err) {
    error = message(err);
  }
}

/** Inputs go in one after another: each starts AXe, and a key must not overtake the text typed before it. */
let queue: Promise<void> = Promise.resolve();
function send(input: SimInput): Promise<void> {
  queue = queue.then(() => sendNow(input));
  return queue;
}

async function sendNow(input: SimInput): Promise<void> {
  if (!device || !status.touch) return;
  installed = false;
  try {
    await transport.call({ method: "simulator.input", params: { device: device.id, input } });
  } catch (err) {
    error = message(err);
  }
}

/** Installs AXe with the person's Homebrew, here: the tab says when it works or why not. */
let installing = $state(false);
/** Said once after an install, until the first tap or key. */
let installed = $state(false);
async function installAxe(): Promise<void> {
  if (installing) return;
  installing = true;
  error = null;
  try {
    await transport.call({ method: "simulator.install_axe", params: {} });
    installed = true;
    onchanged();
  } catch (err) {
    error = message(err);
  } finally {
    installing = false;
  }
}

/** The screen fitted to the stage, larger or smaller, keeping its shape. */
let stageWidth = $state(0);
let stageHeight = $state(0);
const fit = $derived(
  screen && stageWidth > 0 && stageHeight > 0 ? Math.min(stageWidth / screen.width, stageHeight / screen.height) : null,
);

/** Where the pointer went down, and whether a held finger went down for it: a click without a drag is a tap. */
let down: { x: number; y: number; at: { x: number; y: number } | null; held: boolean } | null = null;
let holding: ReturnType<typeof setTimeout> | undefined;
/** A press held this long without a drag is a long press. */
const HOLD_MS = 300;
let shown = $state<HTMLCanvasElement>();
$effect(() => {
  if (shown && screen) shown.getContext("2d")?.drawImage(screen, 0, 0);
});
$effect(() => () => untrack(() => replace(null)));

/** A held finger, moved live while the pointer drags or the wheel scrolls; its steps never wait behind a key. */
const finger = new Finger(async (id, input) => {
  if (!status.touch) return false;
  installed = false;
  try {
    await transport.call({ method: "simulator.input", params: { device: id, input } });
    return true;
  } catch (err) {
    // A failed down means an AXe without held touches: the drag becomes a swipe, said nowhere.
    if (input.kind === "touch" && input.phase !== "down") error = message(err);
    return false;
  }
});
const live = () => status.touch && !finger.broken;
// A new device or a new AXe tries a held finger again; one left down is lifted on the device it is on.
$effect(() => {
  void deviceId;
  void status.touch;
  finger.reset();
  return () => finger.cancel();
});

function point(event: { clientX: number; clientY: number }): { x: number; y: number } | null {
  const rect = shown?.getBoundingClientRect();
  return rect ? onScreen(rect, { x: event.clientX, y: event.clientY }) : null;
}

function press(event: PointerEvent): void {
  if (event.button !== 0 || !shown || event.target !== shown) return;
  (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
  const pressed = { x: event.clientX, y: event.clientY, at: point(event), held: false };
  down = pressed;
  // A press that stays is a long press: the finger goes down where it is.
  clearTimeout(holding);
  holding = setTimeout(() => {
    if (down === pressed) hold(pressed);
  }, HOLD_MS);
}

/** Puts the held finger down where the press began: AXe takes ~0.5 s for it, so a plain click never waits on one. */
function hold(pressed: NonNullable<typeof down>): void {
  clearTimeout(holding);
  if (pressed.held || !live() || !pressed.at || !device) return;
  pressed.held = true;
  finger.down(device.id, pressed.at);
}

function drag(event: PointerEvent): void {
  if (!down || !live()) return;
  if (!down.held && Math.hypot(event.clientX - down.x, event.clientY - down.y) >= STILL) hold(down);
  const at = point(event);
  if (down.held && at) finger.move(at);
}

function release(event: PointerEvent): void {
  const from = down;
  down = null;
  clearTimeout(holding);
  if (!from) return;
  const rect = shown?.getBoundingClientRect();
  if (!rect) return;
  if (from.held) void finger.up(onScreen(rect, { x: event.clientX, y: event.clientY }));
  // A click is one tap; an AXe without held touches gets the whole drag as one swipe.
  else void send(gesture(rect, from, live() ? from : { x: event.clientX, y: event.clientY }));
}

function cancel(): void {
  down = null;
  clearTimeout(holding);
  finger.cancel();
}

/** A wheel or trackpad scrolls the app under the pointer, as on a phone. */
function wheel(event: WheelEvent): void {
  const rect = shown?.getBoundingClientRect();
  if (!live() || !rect || rect.width === 0 || rect.height === 0 || event.target !== shown) return;
  event.preventDefault();
  // Lines and pages in CSS pixels, as browsers scroll them.
  const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? rect.height : 1;
  const at = onScreen(rect, { x: event.clientX, y: event.clientY });
  if (!device) return;
  finger.wheel(device.id, at, {
    x: ((event.deltaX * unit) / rect.width) * SCREEN_SPAN,
    y: ((event.deltaY * unit) / rect.height) * SCREEN_SPAN,
  });
}

// Keys typed close together go in as one text.
let pending = "";
let flush: ReturnType<typeof setTimeout> | undefined;
function go(): void {
  const all = pending;
  pending = "";
  clearTimeout(flush);
  if (all) void send({ kind: "text", text: all });
}
function key(event: KeyboardEvent): void {
  const special = status.touch ? pressed(event) : null;
  if (special) {
    event.preventDefault();
    go();
    void send({ kind: "key", key: special });
    return;
  }
  const text = typed(event);
  if (text === null || !status.touch) return;
  event.preventDefault();
  pending += text;
  clearTimeout(flush);
  if (new TextEncoder().encode(pending).length >= TEXT_FLUSH) go();
  else flush = setTimeout(go, 60);
}
$effect(() => () => {
  clearTimeout(flush);
  clearTimeout(holding);
});
</script>

<div class="sim" data-testid="simulator">
  {#if device}
    <!-- An application: it takes clicks, drags and keys like the phone it shows. No native tooltip on it:
         it fills the side, so one showed on every rest of the pointer and stayed over the list's
         floating conversation (owner, 2026-12-07); the hint is the device name's tooltip. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div
      class="stage"
      role="application"
      aria-label="{device.name} screen"
      aria-roledescription="simulator"
      aria-describedby={status.touch ? hintId : undefined}
      tabindex={screen && status.touch ? 0 : -1}
      data-testid="simulator-stage"
      bind:clientWidth={stageWidth}
      bind:clientHeight={stageHeight}
      onpointerdown={press}
      onpointermove={drag}
      onpointerup={release}
      onpointercancel={cancel}
      onblur={cancel}
      {@attach (stage: HTMLElement) => {
        // Not passive: the page must not scroll under a wheel that scrolls the phone.
        stage.addEventListener("wheel", wheel, { passive: false });
        return () => stage.removeEventListener("wheel", wheel);
      }}
      onkeydown={key}
      data-page-keys="a"
    >
      {#if status.touch}<span id={hintId} class="visually-hidden">{TOUCH_HINT}</span>{/if}
      {#if screen}
        <canvas
          bind:this={shown}
          width={screen.width}
          height={screen.height}
          style:width={fit ? `${Math.floor(screen.width * fit)}px` : undefined}
          style:height={fit ? `${Math.floor(screen.height * fit)}px` : undefined}
          data-testid="simulator-screen"
        ></canvas>
      {:else}
        <p class="line wait" data-testid="simulator-wait">
          {waiting}
        </p>
      {/if}
    </div>
    <div class="row">
      <span class="name" title={status.touch ? `${device.runtime}\n${TOUCH_HINT}` : device.runtime}>{device.name}</span>
      {#if whose}<span class="line" title="Nothing of this project's runs" data-testid="simulator-whose">from {whose}</span>{/if}
      <span class="spacer"></span>
      {#if status.touch}<button type="button" class="btn quiet sm" onclick={() => void send({ kind: "home" })}>Home</button>{/if}
      {#if !shared && !whose && project}<button
          type="button"
          class="btn quiet sm"
          title="Agents of this project may then see and tap it"
          disabled={starting !== null}
          onclick={() => void start(device.id)}>Let agents use it</button
        >{/if}
      <button
        type="button"
        class="btn quiet sm"
        title="Show it in Xcode's Simulator window too, where signing in and typing are easier"
        onclick={() => void openWindow(device.id)}>Open in Simulator</button
      >
      <button type="button" class="btn quiet sm" onclick={() => void stop(device.id)}>Stop</button>
    </div>
    <CrashLine device={device.id} name={device.name} />
    <SavedLine device={device.id} />
    {#if !status.touch}<p class="line" data-testid="simulator-axe">
        {#if installing}Installing AXe with Homebrew…{:else}Taps and typing need AXe.
          <button
            type="button"
            class="btn quiet sm"
            title="Installs AXe with Homebrew (brew install cameroncooke/axe/axe)"
            onclick={() => void installAxe()}>Install AXe</button
          >{/if}
      </p>{:else if installed}<p class="line" data-testid="simulator-axe">AXe is installed.</p>{/if}
  {:else if status.devices.length === 0}
    <p class="line">No iOS simulators. Add one in Xcode, Window, Devices and Simulators.</p>
  {:else}
    <ul class="devices" aria-label="Simulators">
      {#each status.devices as each (each.id)}
        <li>
          <span class="name">{each.name}</span>
          <span class="line">{each.runtime}</span>
          <span class="spacer"></span>
          <button type="button" class="btn quiet sm" disabled={starting !== null} onclick={() => void start(each.id)}
            >{starting === each.id ? "Starting" : "Start"}</button
          >
        </li>
      {/each}
    </ul>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</div>

<style>
  .sim {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
  }
  .stage {
    display: flex;
    flex: 1;
    overflow: hidden;
    align-items: center;
    justify-content: center;
    min-height: 0;
  }
  .stage:focus-visible {
    outline: none;
  }
  .stage:focus-visible canvas {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  canvas {
    max-width: 100%;
    max-height: 100%;
    border-radius: var(--r-md);
    touch-action: none;
    user-select: none;
  }
  .row,
  .devices li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .devices {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .spacer {
    flex: 1;
  }
  .wait {
    max-width: 32ch;
    text-align: center;
  }
  .line,
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
</style>
