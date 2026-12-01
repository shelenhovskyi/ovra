<script lang="ts" module>
let sheets = 0;
</script>

<script lang="ts">
// The sheet's frame (docs/specs/redesign-board.md, 2.2): a header and a
// footer that never scroll, a row of tabs, the body that scrolls, and a rail
// beside it where there is room. Everything the person must act on goes in
// the footer. The frame owns Close, Escape, focus and the "Hide or show the
// board" command (its button is the top bar's Board | Code): it takes
// the focus when it opens, Escape closes it unless something over it is
// open, and the window gives the focus back on close. Where it lies is the
// window's (`BoardShell`); what it shows is the caller's snippets.
import type { Snippet } from "svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { settingsWindow } from "../settings/window.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { morph } from "../kit/motion";
import { keepScroll, sheetKey, sheetMemory } from "./memory.svelte";

let {
  label,
  active = true,
  title,
  actions,
  tabs,
  body,
  side,
  footer,
  panel,
}: {
  /** The sheet's name, for screen readers and for the header when there is no `title`. */
  label: string;
  /** False while the sheet stays mounted but hidden (the project's Code): then it has no keys and takes no focus. */
  active?: boolean;
  title?: Snippet;
  actions?: Snippet;
  tabs?: Snippet;
  body: Snippet;
  side?: Snippet;
  footer?: Snippet;
  /** With `tabs`: the body is the tab panel `id`, named by the selected tab's id `tab`. */
  panel?: { id: string; tab: string };
} = $props();

const { workspace } = useOvra();
const target = $derived(workspace.place.sheet);
const key = $derived(target ? sheetKey(target) : "");
const wide = $derived(sheetMemory.of(key).wide);
/** The body keeps a scroll position per tab. */
const scrollName = $derived(target?.kind === "task" ? `body:${target.tab}` : "body");

/** A sheet stays mounted under another one (the project's Code), so each has its own heading id. */
const headingId = `sheet-title-${++sheets}`;
let node: HTMLElement;
let heading: HTMLElement;

/** The sheet grows over column 1 (or gives it back) in one movement. */
function hideBoard(): void {
  morph(() => sheetMemory.set(key, { wide: !wide }));
}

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
  if (!active) return;
  // A newly opened sheet takes the focus, unless what opened it already moved it inside.
  if (!node.contains(document.activeElement)) heading.focus();
  document.addEventListener("keydown", escape);
  const off = [registerBoardCommand("sheet.close", close), registerBoardCommand("sheet.hide_board", hideBoard)];
  return () => {
    document.removeEventListener("keydown", escape);
    for (const unregister of off) unregister();
  };
});
</script>

<div class="sheet" role="dialog" aria-labelledby={headingId} data-testid="sheet" bind:this={node}>
  <!-- Not <header>/<footer>: inside the sheet they would read as a second banner and contentinfo of the window. -->
  <div class="head">
    <h2 id={headingId} class="title" title={label} tabindex="-1" bind:this={heading}>
      {#if title}{@render title()}{:else}{label}{/if}
    </h2>
    <span class="actions">
      {@render actions?.()}
      <!-- The project's Code is put away by Board in the top bar (or Escape). -->
      {#if target?.kind !== "code"}
        <button
          type="button"
          class="btn quiet icon"
          aria-label={`Close ${label}`}
          title="Close (Escape)"
          aria-keyshortcuts="Escape"
          onclick={close}><Icon name="close" small /></button
        >
      {/if}
    </span>
  </div>
  {#if tabs}<div class="tabs">{@render tabs()}</div>{/if}
  <div class="middle">
    <div
      class="body"
      id={panel?.id}
      role={panel ? "tabpanel" : undefined}
      aria-labelledby={panel?.tab}
      use:keepScroll={scrollName}
    >
      {@render body()}
    </div>
    {#if side}<div class="side">{@render side()}</div>{/if}
  </div>
  {#if footer}<div class="foot">{@render footer()}</div>{/if}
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
    /* Opening slides in a little from the right; Hide board morphs it (motion.ts). */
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
    container: sheet-head / inline-size;
    padding: var(--sp-2) var(--sp-2) var(--sp-2) var(--pad-panel);
  }
  /* As wide as its text, so the focus ring hugs it; the actions keep to the right.
     In a narrow sheet the state drops how long it waits, so a long title keeps some room. */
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
  .actions {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--gap-ctl);
  }
  .tabs {
    min-width: 0;
    padding-inline: var(--pad-panel);
  }
  .middle {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    overflow: auto;
  }
  .side {
    flex: none;
    min-height: 0;
    overflow: auto;
  }
  .foot {
    flex: none;
    min-width: 0;
    padding: var(--sp-2) var(--pad-panel);
  }
  /* Forced colours drop the shadow that lifts the sheet off the board. */
  @media (forced-colors: active) {
    .sheet {
      border: 1px solid CanvasText;
    }
  }
</style>
