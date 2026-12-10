<script lang="ts">
// Settings > General, in the desktop app only: the menu-bar icon, the Dock
// badge, Open at login and Keep running when closed, the shortcut that brings
// Ovra up from any app and the `ovra` command.
import { tick } from "svelte";
import { formatShortcut, isApple } from "../keys/shortcut";
import { useOvra } from "../shell/context";
import BackgroundFields from "./BackgroundFields.svelte";
import CommandLineField from "./CommandLineField.svelte";
import { DEFAULT_SHORTCUT, pressedKeys } from "./keys";
import { outsidePrefs } from "./prefs.svelte";

const { transport } = useOvra();
const apple = isApple();

let recording = $state(false);
let recorder = $state<HTMLButtonElement>();
let change = $state<HTMLButtonElement>();

// Focus follows the row: onto the button that listens, then back to Change.
$effect(() => {
  if (recording) recorder?.focus();
});

function stop(): void {
  recording = false;
  void tick().then(() => change?.focus());
}

function record(event: KeyboardEvent): void {
  if (event.code === "Tab") return;
  event.preventDefault();
  event.stopPropagation();
  if (event.code === "Escape") {
    stop();
    return;
  }
  const keys = pressedKeys(event, apple);
  if (!keys) return;
  outsidePrefs.shortcut = keys;
  stop();
}
</script>

{#if transport.setAttention}
  <div class="xrow">
    <span class="text">
      <label for="outside-icon">Icon in the menu bar</label>
      <span class="hint" id="outside-icon-why">Shows what needs you and what runs.</span>
    </span>
    <input
      id="outside-icon"
      type="checkbox"
      role="switch"
      checked={outsidePrefs.icon}
      onchange={(e) => (outsidePrefs.icon = e.currentTarget.checked)}
      aria-describedby="outside-icon-why"
      data-testid="outside-icon"
    />
  </div>
  <div class="xrow">
    <span class="text">
      <label for="outside-badge">Count on the Dock icon</label>
    </span>
    <input
      id="outside-badge"
      type="checkbox"
      role="switch"
      checked={outsidePrefs.badge}
      onchange={(e) => (outsidePrefs.badge = e.currentTarget.checked)}
      data-testid="outside-badge"
    />
  </div>
  <BackgroundFields />
  <div class="xrow" data-testid="outside-shortcut">
    <span class="text">
      <span id="outside-shortcut-label">Open from anywhere</span>
      <span class="hint" id="outside-shortcut-why"
        >{#if recording}Press the keys, with Alt or two modifier keys. Esc to cancel.{:else}Opens Ovra with the Coordinator's box.{/if}</span
      >
    </span>
    <span class="keys">
      {#if recording}
        <button
          type="button"
          class="btn sm recording"
          bind:this={recorder}
          aria-describedby="outside-shortcut-label outside-shortcut-why"
          onkeydown={record}
          onblur={() => (recording = false)}
          data-testid="outside-shortcut-record">Press keys…</button
        >
      {:else if outsidePrefs.shortcut}
        <kbd data-testid="outside-shortcut-keys">{formatShortcut(outsidePrefs.shortcut, apple)}</kbd>
        <button
          type="button"
          class="btn sm"
          bind:this={change}
          aria-describedby="outside-shortcut-label"
          onclick={() => (recording = true)}>Change</button
        >
        <button
          type="button"
          class="btn sm"
          aria-describedby="outside-shortcut-label"
          onclick={() => (outsidePrefs.shortcut = null)}>Turn off</button
        >
      {:else}
        <button
          type="button"
          class="btn sm"
          aria-describedby="outside-shortcut-label"
          onclick={() => (outsidePrefs.shortcut = DEFAULT_SHORTCUT)}
          >Use {formatShortcut(DEFAULT_SHORTCUT, apple)}</button
        >
        <button
          type="button"
          class="btn sm"
          bind:this={change}
          aria-describedby="outside-shortcut-label"
          onclick={() => (recording = true)}>Other keys…</button
        >
      {/if}
    </span>
  </div>
  {#if outsidePrefs.shortcutError}
    <p class="error" role="alert" data-testid="outside-shortcut-error">{outsidePrefs.shortcutError}</p>
  {/if}
  <CommandLineField />
{/if}

<style>
  .keys {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  kbd {
    padding: 2px var(--sp-2);
    font: var(--t-small);
    color: var(--text);
    background: var(--s3);
    border-radius: var(--r-control);
  }
  .recording {
    color: var(--accent);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
