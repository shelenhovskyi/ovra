<script lang="ts">
// The header button (and the "Agent browser" command) that shows or hides the
// browser pane. It counts the navigations waiting for an answer, so a hidden
// pane does not keep an agent waiting unseen.
import { registerCommand } from "../keys/commands";
import { useOvra } from "../shell/context";
import { sessionBrowsers } from "./browser.svelte";

/** Whether to show the header button; the shell opens this from the palette or its shortcut instead. */
let { trigger = true }: { trigger?: boolean } = $props();
const { transport } = useOvra();
const browsers = sessionBrowsers(transport);

let button = $state<HTMLButtonElement>();
let returnTo: HTMLElement | null = null;
let wasShown = false;
const waiting = $derived(browsers.asks.length);

$effect(() => registerCommand({ id: "browser.toggle", title: "Agent browser", keys: "Mod+Shift+B", run: toggle }));

// Hiding the pane gives focus back to where it was before, if focus went with the pane.
$effect(() => {
  const shown = browsers.shown;
  const hidden = wasShown && !shown;
  wasShown = shown;
  if (!hidden) return;
  const back = returnTo;
  returnTo = null;
  if (document.activeElement === document.body || !document.activeElement) (back?.isConnected ? back : button)?.focus();
});

function toggle(): void {
  if (!browsers.shown) {
    const active = document.activeElement;
    returnTo = active instanceof HTMLElement && active !== document.body ? active : null;
  }
  browsers.shown = !browsers.shown;
}
</script>

{#if trigger}
  <button
    type="button"
    class="open-browser"
    data-testid="open-browser"
    aria-expanded={browsers.shown}
    aria-label={waiting > 0 ? `Browser, ${waiting} waiting for you` : "Browser"}
    bind:this={button}
    onclick={toggle}
  >
    Browser
    {#if waiting > 0}<span class="badge" aria-hidden="true">{waiting}</span>{/if}
  </button>
{/if}

<style>
  button {
    font: inherit;
    padding: var(--sp-1) var(--sp-3);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .badge {
    margin-left: var(--sp-1);
    padding: 0 var(--sp-1);
    font-size: var(--fs-ui-sm);
    font-weight: 600;
    color: var(--warn);
    background: var(--warn-soft);
    border-radius: 8px;
  }
</style>
