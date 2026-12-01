<script lang="ts">
// The frame of a main-area view (main-view.svelte.ts): its title, what the
// view puts beside it, and the view's content, which scrolls on its own.
// The view's tab above it (in the shell) has the close button. The title
// takes focus when the view opens; Escape closes it, unless something
// inside used the key first. In a field with text, Escape first leaves the
// field for the title and keeps the text. In the board's sheet the sheet has
// the title and Escape, and the frame keeps only what the view puts beside
// its title, above the content.
import type { Snippet } from "svelte";
import { inSheet } from "../sheet/views";
import { type MainViewName, mainView, VIEW_TITLES } from "./main-view.svelte";

let { name, testid, tools, children }: { name: MainViewName; testid?: string; tools?: Snippet; children: Snippet } =
  $props();

const id = $props.id();
const sheeted = inSheet();

function focusTitle(title: HTMLElement): void {
  // A view opened from a menu or a shortcut: the person reads it from the top.
  if (!title.closest("section")?.contains(document.activeElement)) title.focus();
}

/** Text fields whose Escape leaves the field rather than the view. */
const TEXT = new Set(["text", "search", "url", "email", "number", "tel", "password"]);

function filled(target: EventTarget | null): boolean {
  if (target instanceof HTMLTextAreaElement) return target.value !== "";
  return target instanceof HTMLInputElement && TEXT.has(target.type) && target.value !== "";
}

function onkeydown(event: KeyboardEvent): void {
  if (event.code !== "Escape" || event.defaultPrevented) return;
  event.preventDefault();
  if (filled(event.target)) {
    // Out of habit, or to close the browser's suggestions: the typed text stays, the next Escape closes.
    if (event.currentTarget instanceof HTMLElement) event.currentTarget.querySelector<HTMLElement>("h2")?.focus();
    return;
  }
  mainView.close();
}
</script>

{#if sheeted}
  <div class="view-frame sheeted" data-testid={testid}>
    {#if tools}<div class="sheet-tools">{@render tools()}</div>{/if}
    <div class="content">{@render children()}</div>
  </div>
{:else}
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<section class="view-frame" aria-labelledby={`${id}-title`} data-testid={testid} {onkeydown}>
  <header>
    <h2 id={`${id}-title`} tabindex="-1" {@attach focusTitle}>{VIEW_TITLES[name]}</h2>
    {@render tools?.()}
  </header>
  <div class="content">{@render children()}</div>
</section>
{/if}

<style>
  .view-frame {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--s2);
  }
  header {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-3);
    min-height: 44px;
    padding: var(--sp-1) var(--sp-2) 0 var(--sp-5);
  }
  /* The sheet draws the surface. */
  .sheeted {
    background: none;
  }
  .sheet-tools {
    display: flex;
    flex: none;
    gap: var(--gap-ctl);
    justify-content: flex-end;
    padding: 0 var(--pad-panel) var(--sp-2);
  }
  h2 {
    margin: 0;
    font: var(--t-title2);
    letter-spacing: -0.02em;
  }
  .content {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    overflow: auto;
  }
</style>
