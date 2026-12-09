<script lang="ts">
// The window's context menu, mounted once by the shell; `openContextMenu`
// (context-menu.svelte.ts) fills it. It opens at the asked point, kept inside
// the viewport. Arrow keys, Home, End and a first letter move between items,
// Enter or Space runs one; holding Alt (Option) shows and runs an item's
// `alt` variant. Escape, Tab or a press outside closes it and gives
// focus back to where it was.

import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import { scrollEnd } from "../kit/scroll-end";
import { menuTarget } from "../shell/menu";
import {
  clampToViewport,
  closeContextMenu,
  contextMenu,
  keepingSelection,
  keepsNativeMenu,
  type MenuItem,
} from "./context-menu.svelte";

let menu = $state<HTMLElement>();
let place = $state<{ x: number; y: number } | null>(null);
const open = $derived(contextMenu.open);
// Alt (Option) is held: items with an `alt` variant show and run it.
let altHeld = $state(false);
const modifierEvents = ["keydown", "keyup", "pointermove"] as const;

function items(): HTMLElement[] {
  return [
    ...(menu?.querySelectorAll<HTMLElement>("[role=menuitem], [role=menuitemcheckbox], [role=menuitemradio]") ?? []),
  ];
}

// Each opening: keep the menu inside the window and focus its first item.
$effect(() => {
  const current = contextMenu.open;
  if (!current || !menu) {
    place = null;
    return;
  }
  const box = menu.getBoundingClientRect();
  place = clampToViewport(current.x, current.y, box, { width: window.innerWidth, height: window.innerHeight });
  const first = items().find((item) => item.getAttribute("aria-disabled") !== "true") ?? menu;
  // Selected words stay selected while the menu is open, so its Copy has them.
  keepingSelection(() => first.focus());
});

// A press outside closes it; so does leaving the window or resizing it.
$effect(() => {
  if (!open) return;
  const onPointerDown = (event: PointerEvent) => {
    if (!menu?.contains(event.target as Node | null)) closeContextMenu(true);
  };
  const away = () => closeContextMenu(false);
  const onModifier = (event: KeyboardEvent | PointerEvent) => {
    altHeld = event.altKey;
  };
  altHeld = false;
  document.addEventListener("pointerdown", onPointerDown, true);
  for (const type of modifierEvents) window.addEventListener(type, onModifier, true);
  window.addEventListener("blur", away);
  window.addEventListener("resize", away);
  return () => {
    document.removeEventListener("pointerdown", onPointerDown, true);
    for (const type of modifierEvents) window.removeEventListener(type, onModifier, true);
    window.removeEventListener("blur", away);
    window.removeEventListener("resize", away);
  };
});

/** Each entry with a key of its own: its label, numbered when it repeats; a separator by the item before it. */
function keyed(entries: (MenuItem | "separator")[]): { entry: MenuItem | "separator"; key: string }[] {
  const seen = new Map<string, number>();
  let before = "";
  return entries.map((entry) => {
    const name = entry === "separator" ? `separator after ${before}` : entry.label;
    if (entry !== "separator") before = entry.label;
    const n = (seen.get(name) ?? 0) + 1;
    seen.set(name, n);
    return { entry, key: n === 1 ? name : `${name} (${n})` };
  });
}

/** The item as it reads now: its `alt` variant while Alt is held. */
function current(item: MenuItem): { label: string; run: () => void | Promise<void> } {
  return altHeld && item.alt ? item.alt : item;
}

function choose(item: MenuItem, event: MouseEvent): void {
  if (item.disabled) return;
  const chosen = (altHeld || event.altKey) && item.alt ? item.alt : item;
  // Focus goes back first, so what the item opens (a search field, a dialog) can take it.
  closeContextMenu(true);
  void (async () => {
    try {
      await chosen.run();
    } catch (error) {
      console.error(`menu item ${chosen.label} failed`, error);
    }
  })();
}

function onKeydown(event: KeyboardEvent): void {
  // The menu has the keyboard while it is open: no shortcut runs behind it.
  event.stopPropagation();
  if (event.code === "Escape" || event.code === "Tab") {
    event.preventDefault();
    closeContextMenu(true);
    return;
  }
  const next = menuTarget(event, items());
  if (!next) return;
  event.preventDefault();
  next.focus();
}

/** A right-click no panel answered: the web view's menu only where it helps (`keepsNativeMenu`). */
function onDocumentMenu(event: MouseEvent): void {
  if (event.defaultPrevented) return;
  if (!keepsNativeMenu(event.target, String(window.getSelection() ?? ""), inBrowserTab())) event.preventDefault();
}

function shown(keys: string): string {
  return formatShortcut(liveKeys(keys, inBrowserTab()), isApple());
}
</script>

<svelte:document oncontextmenu={onDocumentMenu} />

{#if open}
  <div
    class="menu"
    {@attach scrollEnd}
    role="menu"
    tabindex="-1"
    data-testid="context-menu"
    style:left={`${place?.x ?? open.x}px`}
    style:top={`${place?.y ?? open.y}px`}
    bind:this={menu}
    onkeydown={onKeydown}
    oncontextmenu={(event) => event.preventDefault()}
  >
    <!-- Keyed by what each item is, not where: an item the list drops while the menu is open takes its
         button along, so a click aimed at it never runs the item that moved up into its place. -->
    {#each keyed(open.entries) as { entry, key } (key)}
      {#if entry === "separator"}
        <div class="separator" role="separator"></div>
      {:else}
        <button
          type="button"
          role={entry.checked === undefined ? "menuitem" : entry.radio ? "menuitemradio" : "menuitemcheckbox"}
          aria-checked={entry.checked}
          tabindex="-1"
          class:danger={entry.danger}
          aria-disabled={entry.disabled ? "true" : undefined}
          aria-keyshortcuts={entry.keys ? liveKeys(entry.keys, inBrowserTab()) : undefined}
          title={entry.alt ? `Hold ${isApple() ? "Option" : "Alt"}: ${entry.alt.label}` : undefined}
          onclick={(event) => choose(entry, event)}
        >
          {#if entry.checked !== undefined}<span class="check" aria-hidden="true">{entry.checked ? "✓" : ""}</span
            >{/if}{current(entry).label}
          {#if entry.keys}<kbd aria-hidden="true">{shown(entry.keys)}</kbd>{/if}
        </button>
      {/if}
    {/each}
  </div>
{/if}

<style>
  /* docs/design/components.md, "Menus, context menus, tooltips". */
  .menu {
    position: fixed;
    z-index: 150;
    min-width: 200px;
    max-width: min(360px, calc(100vw - 8px));
    max-height: calc(100vh - 8px);
    overflow-y: auto;
    padding: var(--sp-2) var(--sp-2) calc(var(--sp-2) + var(--end-room, 0px));
    /* The surface and ring of popovers and the palette: one menu look. */
    background: var(--menu);
    backdrop-filter: var(--menu-blur);
    border-radius: var(--r-md);
    box-shadow: var(--card-shadow);
    animation: menu-in var(--dur-2) var(--ease-out);
    transform-origin: top left;
  }
  @keyframes menu-in {
    from {
      opacity: 0;
      transform: scale(0.97);
    }
  }
  .menu:focus {
    outline: none;
  }
  button {
    display: flex;
    align-items: center;
    width: 100%;
    min-height: var(--ctl-sm);
    padding: 0 var(--sp-3);
    font: var(--t-small);
    color: var(--text);
    text-align: left;
    white-space: nowrap;
    background: transparent;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  button:focus {
    outline: none;
  }
  .danger {
    color: var(--danger);
  }
  /* A right-click focuses the first item without marking it; keys mark the focused one. */
  button:hover,
  button:focus-visible {
    background: var(--sel-focus);
  }
  button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .danger:hover,
  .danger:focus-visible {
    background: var(--danger-soft);
  }
  button[aria-disabled="true"] {
    color: var(--text-3);
    background: transparent;
  }
  /* Check items keep their names in one column, checked or not. */
  .check {
    flex: none;
    width: 1.25em;
  }
  kbd {
    margin-left: auto;
    padding-left: var(--sp-6);
    font: 12px var(--font);
    color: var(--text-2);
  }
  .separator {
    height: 1px;
    margin: var(--sp-1) var(--sp-3);
    background: var(--s3);
  }
  @media (forced-colors: active) {
    .menu {
      border: 1px solid CanvasText;
    }
    button:focus-visible {
      outline: 2px solid Highlight;
    }
  }
</style>
