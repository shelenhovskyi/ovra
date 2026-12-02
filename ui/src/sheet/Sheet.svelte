<script lang="ts" module>
let sheets = 0;
</script>

<script lang="ts">
// The sheet's frame in the centre (docs/specs/redesign-board.md, 2.2) for
// Earlier tasks and the small views: a header and a row of tabs that never
// scroll, and the body that scrolls. The frame owns Close, Escape and focus:
// it takes the focus when it opens, Escape closes it unless something over
// it is open, and the window gives the focus back on close. Where it lies is
// the window's (`ListShell`); what it shows is the caller's snippets.
import type { Snippet } from "svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";

let {
  label,
  tabs,
  body,
}: {
  /** The sheet's name, for screen readers and the header. */
  label: string;
  tabs?: Snippet;
  body: Snippet;
} = $props();

const { workspace } = useOvra();

const headingId = `sheet-title-${++sheets}`;
let node: HTMLElement;
let heading: HTMLElement;

function close(): void {
  workspace.closeSheet();
}

/** Escape closes the sheet when it is the innermost thing: not under a popover, Settings or the palette. */
function escape(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented) return;
  if (settingsWindow.open || workspace.paletteOpen || node.closest("[inert]")) return;
  event.preventDefault();
  close();
}

$effect(() => {
  // A newly opened sheet takes the focus, unless what opened it already moved it inside.
  if (!node.contains(document.activeElement)) heading.focus();
  document.addEventListener("keydown", escape);
  const off = registerBoardCommand("sheet.close", close);
  return () => {
    document.removeEventListener("keydown", escape);
    off();
  };
});
</script>

<div class="sheet" role="dialog" aria-labelledby={headingId} data-testid="sheet" bind:this={node}>
  <!-- Not <header>/<footer>: inside the sheet they would read as a second banner and contentinfo of the window. -->
  <div class="head">
    <h2 id={headingId} class="title" title={label} tabindex="-1" bind:this={heading}>{label}</h2>
    <button
      type="button"
      class="btn quiet icon"
      aria-label={`Close ${label}`}
      title="Close (Escape)"
      aria-keyshortcuts="Escape"
      onclick={close}><Icon name="close" small /></button
    >
  </div>
  {#if tabs}<div class="tabs">{@render tabs()}</div>{/if}
  <div class="body">{@render body()}</div>
</div>

<style>
  .sheet {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
    overflow: clip;
    border-radius: var(--r-lg);
    background: var(--s1);
    box-shadow: var(--card-shadow);
    /* Opening slides in a little from the right. */
    animation: sheet-in var(--dur-4) var(--ease-out);
    view-transition-name: sheet;
  }
  @keyframes sheet-in {
    from {
      opacity: 0;
      transform: translateX(var(--sp-6));
    }
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    min-width: 0;
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--pad-panel);
  }
  /* As wide as its text, so the focus ring hugs it; Close keeps to the right. */
  .title {
    flex: 0 1 auto;
    min-width: 0;
    margin: 0 auto 0 0;
    overflow: hidden;
    font-size: var(--fs-ui);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title:focus:not(:focus-visible) {
    outline: 0;
  }
  .tabs {
    min-width: 0;
    padding-inline: var(--pad-panel);
  }
  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
    overflow: auto;
  }
  /* Forced colours drop the shadow that lifts the sheet. */
  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
