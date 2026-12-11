<script lang="ts" module>
import { registerContextKeys } from "../keys/context-keys";

// This panel's own keys, for Settings > Keyboard; the panel handles them itself.
registerContextKeys(
  [
    { keys: "Shift+F10", title: "Open the tab's menu (also the Menu key)" },
    { keys: "Left/Right", title: "Previous or next tab" },
    { keys: "Delete", title: "Close the tab" },
  ].map((key) => ({ ...key, where: "Tabs" })),
);
</script>

<script lang="ts">
// Tabs for the open files of the project, above the main area. One Tab stop
// for the strip; arrows, Home and End move between tabs, Delete closes one.
// Closing a tab with unsaved text asks Save / Don't save / Cancel in a
// modal dialog; Cancel puts focus back where it was. Edit / View lives in
// the file's own bar, so it never scrolls away with the tabs. The strip fades
// at an edge that has more tabs beyond it.
// The preview tab (a file opened with a single click) has an italic name;
// a double click keeps it. A pin shows only on pinned tabs: they come
// first, show only their name and trade the close button for the pin, which
// unpins. Pinning is in the tab's menu and the command palette, so an
// unpinned tab offers only Close and never shows two icons.
// A git diff shown in the main area is the last tab, selected while it shows.
// A tab's context menu (right click, Shift+F10, the Menu key): the file's
// path and places first, then pinning and the other editor group, then the
// ways to close tabs. With two editor groups each has its own strip; a tab
// can be dragged onto the other group (docs/specs/split-editor.md), or
// within its strip to reorder, with a line where it would land; Escape
// cancels the drag.
import { tick } from "svelte";
import { listCommands } from "../keys/commands";
import { runCommand } from "../keys/keybindings";
import { pressDrag } from "../kit/press-drag";
import type { ProjectId } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { isMenuKey, openContextMenu } from "../menu/context-menu.svelte";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import FileIcon from "../shell/file-icons/FileIcon.svelte";
import Icon from "../shell/Icon.svelte";
import type { GroupIndex } from "../shell/workspace.svelte";
import { revealLabel } from "../tree/ops";
import { pathEntries } from "./context-menu";
import { tabLabels } from "./labels";
import {
  answerClose,
  closeOtherTabs,
  closeSavedTabs,
  closeTabsToTheRight,
  dragging,
  tabDrops,
  moveTab,
  requestClose,
  show,
  splitRight,
  tabs,
} from "./open-files.svelte";

let { group = 0 }: { group?: GroupIndex } = $props();

const { transport, workspace } = useOvra();
/** This group's tabs. */
const own = $derived(tabs.groups[group] ?? null);
/** Commands act on the focused group: an action on one of these tabs focuses it first. */
const focusHere = () => workspace.focusGroup(group);

let strip = $state<HTMLDivElement>();
let dialog = $state<HTMLDialogElement>();
/** What had focus before the close question, for Cancel. */
let beforeQuestion: HTMLElement | null = null;
/** Whether more tabs are hidden past the left or right edge of the strip. */
let more = $state({ start: false, end: false });

function measure(): void {
  if (!strip) return;
  const { scrollLeft, scrollWidth, clientWidth } = strip;
  more = { start: scrollLeft > 1, end: scrollLeft + clientWidth < scrollWidth - 1 };
}

$effect(() => {
  const target = strip;
  if (!target || typeof ResizeObserver === "undefined") return;
  const observer = new ResizeObserver(measure);
  observer.observe(target);
  return () => observer.disconnect();
});

$effect(() => {
  void own?.files.length;
  void tick().then(measure);
});

/** Where a tab dragged within this strip would land: before the tab at this index; null while none is. */
let dropAt = $state<number | null>(null);

/**
 * A press on a tab may drag it (`kit/press-drag.ts`: the app's web view takes
 * HTML drag and drop for files): over this strip it lands before the first tab
 * whose middle is right of the pointer; over the other group, in that group.
 */
function dragFrom(event: PointerEvent, path: string): void {
  pressDrag(event, {
    start: () => (dragging.tab = { group, path }),
    move: (at, moved) => {
      dropAt = strip && at && strip.contains(at) ? landing(moved.clientX) : null;
      dragging.over = dropAt === null ? otherGroup(at) : null;
    },
    drop: () => {
      if (dropAt !== null) own?.moveTo(path, dropAt);
      else if (dragging.over !== null) tabDrops.get(dragging.over)?.(path);
    },
    end: () => {
      dragging.tab = null;
      dragging.over = null;
      dropAt = null;
    },
  });
}

function landing(x: number): number {
  const tabs = [...(strip?.querySelectorAll<HTMLElement>('[role="tab"][data-path]') ?? [])];
  const at = tabs.findIndex((tab) => {
    const box = (tab.parentElement ?? tab).getBoundingClientRect();
    return x < box.left + box.width / 2;
  });
  return at < 0 ? tabs.length : at;
}

/** The other editor group under the pointer, if any. */
function otherGroup(at: Element | null): GroupIndex | null {
  const index = at?.closest<HTMLElement>(".group[data-group]")?.dataset.group;
  const other = index === undefined ? null : (Number(index) as GroupIndex);
  return other !== null && other !== group && tabDrops.has(other) ? other : null;
}

function label(path: string): string {
  const entry = labels.get(path);
  return entry?.hint ? `${entry.name} - ${entry.hint}` : (entry?.name ?? path);
}

function togglePin(path: string): void {
  own?.togglePin(path);
  void focusTab(path);
}

/**
 * Tab labels: the file name, plus for names shared by several tabs the
 * shortest trailing part of the folder that tells them apart (`src` in
 * `pkg-003/src`), shown muted. The full path is in the tooltip.
 */
let labels = $derived(tabLabels(own?.files ?? []));

/** A git diff of this project shown in the main area: a tab of its own, after the files, selected while it shows. */
const diff = $derived(
  workspace.focused && workspace.gitDiff?.project === workspace.project?.id ? workspace.gitDiff : null,
);
const diffName = $derived(diff ? diff.path.slice(diff.path.lastIndexOf("/") + 1) : "");

function closeDiff(): void {
  // The diff view puts focus back where the diff was opened from.
  workspace.gitDiff = null;
}

function ondiffkeydown(event: KeyboardEvent): void {
  const files = own?.files ?? [];
  const target = { ArrowRight: files[0], Home: files[0], ArrowLeft: files.at(-1) }[event.key];
  if (target) {
    event.preventDefault();
    select(target);
  } else if (event.key === "Delete") {
    event.preventDefault();
    closeDiff();
  }
}

async function focusTab(path: string | null): Promise<void> {
  await tick();
  const tab = [...(strip?.querySelectorAll<HTMLElement>('[role="tab"]') ?? [])].find((t) => t.dataset.path === path);
  tab?.focus();
  tab?.parentElement?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

/** After a tab closed: focus the next tab, or the main area when none is left. */
function focusAfterClose(next: string | null | undefined): void {
  // With no tab left, closeTab() moves focus to the tree.
  if (next) void focusTab(next);
}

function close(path: string): void {
  const files = own?.files ?? [];
  const index = files.indexOf(path);
  const next = path === own?.active ? (files[index + 1] ?? files[index - 1]) : own?.active;
  focusHere();
  requestClose(workspace, path);
  if (!tabs.closing) focusAfterClose(next);
}

/** The project's trust card where it is shown, else Settings' trust page, which opens it. */
function reviewTrust(): void {
  tabs.notice = null;
  const card = listCommands().find((c) => c.id === "projects.review_trust");
  if (card) void runCommand(card);
  else openSettings("trust");
}

function select(path: string): void {
  show(workspace, path);
  void focusTab(path);
}

async function revealInOs(project: ProjectId, path: string): Promise<void> {
  try {
    await transport.call({ method: "open.reveal", params: { project, path } });
  } catch (err) {
    tabs.notice = err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err);
  }
}

/** The menu of the tab for `path`; items that do not apply are left out (docs/design/components.md). */
function menu(at: MouseEvent | KeyboardEvent, path: string): void {
  const current = own;
  if (!current) return;
  focusHere();
  const files = current.files;
  const other: GroupIndex = group === 0 ? 1 : 0;
  const unpinned = (p: string) => !current.isPinned(p);
  const after = files.slice(files.indexOf(path) + 1);
  const project = workspace.project;
  openContextMenu(at, [
    ...pathEntries(project?.root ?? null, path, async () => {
      show(workspace, path);
      await tick();
    }),
    project && { label: revealLabel(), run: () => revealInOs(project.id, path) },
    "separator",
    current.preview === path && { label: "Keep tab", run: () => current.makePermanent(path) },
    { label: current.isPinned(path) ? "Unpin tab" : "Pin tab", run: () => togglePin(path) },
    !workspace.other && {
      label: "Split right",
      keys: "Mod+\\",
      run: () => {
        show(workspace, path);
        splitRight(workspace);
      },
    },
    (workspace.other || files.length > 1) && {
      label: "Move to other group",
      run: () => moveTab(workspace, path, other),
    },
    "separator",
    { label: "Close", keys: path === current.active ? "Mod+W" : undefined, run: () => close(path) },
    files.some((p) => p !== path && unpinned(p)) && {
      label: "Close others",
      run: () => closeOtherTabs(workspace, path),
    },
    after.some(unpinned) && { label: "Close to the right", run: () => closeTabsToTheRight(workspace, path) },
    files.some((p) => unpinned(p) && !current.buffers.isDirty(p)) && {
      label: "Close saved",
      run: () => closeSavedTabs(workspace),
    },
    files.some(unpinned) && { label: "Close all", run: () => closeOtherTabs(workspace, null) },
  ]);
}

function onkeydown(event: KeyboardEvent, path: string): void {
  if (isMenuKey(event)) {
    menu(event, path);
    return;
  }
  const files = own?.files ?? [];
  const index = files.indexOf(path);
  const target = {
    ArrowRight: files[(index + 1) % files.length],
    ArrowLeft: files[(index - 1 + files.length) % files.length],
    Home: files[0],
    End: files.at(-1),
  }[event.key];
  if (target) {
    event.preventDefault();
    select(target);
  } else if (event.key === "Delete") {
    event.preventDefault();
    close(path);
  }
}

async function answer(choice: "save" | "discard" | "cancel"): Promise<void> {
  const path = tabs.closing;
  const back = beforeQuestion;
  beforeQuestion = null;
  await answerClose(workspace, choice);
  if (choice === "cancel" && back?.isConnected && !strip?.contains(back)) {
    // Never mind: back to where the person was, usually the text.
    await tick();
    back.focus();
  } else if (choice === "cancel" || own?.files.includes(path ?? "")) void focusTab(path);
  else focusAfterClose(own?.active);
}

// A real modal: the rest of the page is inert and Tab stays inside.
$effect(() => {
  if (tabs.closing && dialog && !dialog.open) {
    beforeQuestion = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    dialog.showModal();
    dialog.querySelector<HTMLButtonElement>("button")?.focus();
  }
});

// Saved some other way (Ctrl+S) while the question is open: nothing left to ask.
$effect(() => {
  const path = tabs.closing;
  if (path && workspace.focused && !tabs.saving && own && !own.buffers.isDirty(path)) void answer("discard");
});

function ondialogkeydown(event: KeyboardEvent): void {
  if (event.key === "Tab" && dialog) {
    // Keep Tab inside the dialog, wrapping at both ends.
    const buttons = [...dialog.querySelectorAll<HTMLButtonElement>("button")];
    const index = buttons.indexOf(document.activeElement as HTMLButtonElement);
    const next = buttons[(index + (event.shiftKey ? -1 : 1) + buttons.length) % buttons.length];
    event.preventDefault();
    next?.focus();
  } else if ((event.ctrlKey || event.metaKey) && event.code === "KeyS") {
    event.preventDefault();
    event.stopPropagation();
    void answer("save");
  }
}

$effect(() => {
  const active = own?.active;
  if (active) void focusTab(null).then(() => scrollToActive());
});

function scrollToActive(): void {
  strip
    ?.querySelector('[aria-selected="true"]')
    ?.parentElement?.scrollIntoView({ block: "nearest", inline: "nearest" });
}
</script>

{#if (own && own.files.length > 0) || diff}
  {@const files = own?.files ?? []}
  {@const selected = diff ? null : (own?.active ?? null)}
  <!-- The tabs take focus, not the strip; it only takes drops. A tab list
       holds only tabs, so the pin and close buttons are for the pointer and
       hidden from screen readers: the keyboard closes with Delete, pins and
       does the rest from the tab's menu (Shift+F10). -->
  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div
    class="tabs"
    class:more-start={more.start}
    class:more-end={more.end}
    role="tablist"
    aria-label="Open files"
    data-testid="tabs"
    bind:this={strip}
    onscroll={measure}
  >
    {#each files as path, index (path)}
      {@const active = path === selected}
      {@const dirty = own?.buffers.isDirty(path) ?? false}
      {@const pinned = own?.isPinned(path) ?? false}
      {@const preview = own?.preview === path}
      <div
        class="tab"
        class:active
        class:pinned
        class:preview
        class:drop-before={dropAt === index}
        class:drop-after={dropAt === files.length && index === files.length - 1}
        title={preview ? `${path} (preview)` : path}
      >
        <button
          type="button"
          role="tab"
          data-path={path}
          aria-selected={active}
          aria-controls="ovra-tabpanel"
          aria-label={`${label(path)}${pinned ? ", pinned" : ""}${preview ? ", preview" : ""}${dirty ? ", unsaved changes" : ""}`}
          tabindex={active || (!diff && !selected && path === files[0]) ? 0 : -1}
          onclick={() => select(path)}
          oncontextmenu={(event) => menu(event, path)}
          ondblclick={() => own?.makePermanent(path)}
          onpointerdown={(event) => dragFrom(event, path)}
          onkeydown={(event) => onkeydown(event, path)}
        >
          <FileIcon name={path.slice(path.lastIndexOf("/") + 1)} />
          <span class="name">{labels.get(path)?.name}</span>
          {#if labels.get(path)?.hint && !pinned}<span class="hint">{labels.get(path)?.hint}</span>{/if}
        </button>
        {#if pinned}
          <button
            type="button"
            class="close"
            class:dirty
            tabindex="-1"
            aria-hidden="true"
            aria-label={`Unpin ${label(path)}`}
            title="Unpin tab"
            onclick={() => togglePin(path)}
            oncontextmenu={(event) => menu(event, path)}
            ><span class="x"><Icon name="pin" small /></span>{#if dirty}<span class="dot"></span
              >{/if}</button
          >
        {:else}
          <button
          type="button"
          class="close"
          class:dirty
          tabindex="-1"
          aria-hidden="true"
          aria-label={dirty ? `Close ${label(path)} (unsaved changes)` : `Close ${label(path)}`}
          title="Close tab"
          onclick={() => close(path)}
          oncontextmenu={(event) => menu(event, path)}
          ><span class="x"><Icon name="close" small /></span>{#if dirty}<span class="dot"></span
            >{/if}</button
          >
        {/if}
      </div>
    {/each}
    {#if diff}
      {@const side = diff.staged ? "staged diff" : "diff"}
      <div class="tab active" title={`${diff.path} (${side})`}>
        <button
          type="button"
          role="tab"
          data-diff-tab
          aria-selected="true"
          aria-controls="ovra-tabpanel"
          aria-label={`${diffName} (${side})`}
          tabindex="0"
          onkeydown={ondiffkeydown}
        >
          <FileIcon name={diffName} />
          <span class="name">{diffName}</span>
          <span class="hint">{side}</span>
        </button>
        <button
          type="button"
          class="close"
          tabindex="-1"
          aria-hidden="true"
          aria-label={`Close ${diffName} (${side})`}
          onclick={closeDiff}><span class="x"><Icon name="close" small /></span></button
        >
      </div>
    {/if}
  </div>
{/if}

<!-- The notice and the close question belong to the focused group, where commands act. -->
{#if tabs.notice && workspace.focused}<p class="notice" role="alert">
    {tabs.notice}
    {#if tabs.notice === tabs.trustNotice}<button type="button" class="btn sm" onclick={reviewTrust}
        >Check and trust…</button
      >{/if}
  </p>{/if}

{#if tabs.closing && workspace.focused}
  {@const closing = tabs.closing}
  <dialog
    class="confirm"
    aria-modal="true"
    aria-labelledby="ovra-close-question"
    bind:this={dialog}
    oncancel={(event) => {
      event.preventDefault();
      void answer("cancel");
    }}
    onkeydown={ondialogkeydown}
  >
    <p id="ovra-close-question">Save changes to {closing} before closing?</p>
    <div class="answers">
      <button type="button" disabled={tabs.saving} onclick={() => answer("save")}
        >{tabs.saving ? "Saving…" : "Save"}</button
      >
      <button type="button" disabled={tabs.saving} onclick={() => answer("discard")}>Don't save</button>
      <button type="button" disabled={tabs.saving} onclick={() => answer("cancel")}>Cancel</button>
    </div>
  </dialog>
{/if}

<style>
  /* The strip sits on --s1; the selected tab takes the editor's --s2 and joins it. */
  .tabs {
    display: flex;
    flex-shrink: 0;
    align-items: flex-end;
    gap: 2px;
    overflow-x: auto;
    padding: var(--sp-1) var(--sp-2) 0;
    background: var(--s1);
    user-select: none;
    scrollbar-width: thin;
    --fade-start: 0px;
    --fade-end: 0px;
  }
  .more-start,
  .more-end {
    mask-image: linear-gradient(
      to right,
      transparent,
      black var(--fade-start),
      black calc(100% - var(--fade-end)),
      transparent
    );
  }
  .more-start {
    --fade-start: 32px;
  }
  .more-end {
    --fade-end: 32px;
  }
  /* Tone, not lines: no underline, no borders. */
  .tab {
    display: flex;
    align-items: center;
    flex-shrink: 0;
    height: var(--ctl-lg);
    box-sizing: border-box;
    border-radius: var(--r-md) var(--r-md) 0 0;
    color: var(--text-2);
  }
  /* Where a dragged tab would land: a 2 px line in the gap before or after a tab. */
  .tab.drop-before,
  .tab.drop-after {
    position: relative;
  }
  .tab.drop-before::before,
  .tab.drop-after::after {
    content: "";
    position: absolute;
    top: 4px;
    bottom: 4px;
    width: 2px;
    border-radius: var(--r-control);
    background: var(--accent);
    pointer-events: none;
  }
  .tab.drop-before::before {
    left: -2px;
  }
  .tab.drop-after::after {
    right: -2px;
  }
  @media (forced-colors: active) {
    .tab.drop-before::before,
    .tab.drop-after::after {
      background: Highlight;
    }
  }
  .tab.preview .name {
    font-style: italic;
  }
  .tab:hover {
    color: var(--text);
  }
  /* Selecting a tab changes only its tone, never its width: the weight
     stays, and every tab keeps its close slot. */
  .tab.active {
    color: var(--text);
    background: var(--s2);
  }
  button {
    font: inherit;
    color: inherit;
    background: none;
    border: none;
    cursor: pointer;
  }
  /* A tab is as wide as its icon and name, up to 240 px (a longer name ends
     in an ellipsis), plus the close or pin slot that every tab keeps. */
  [role="tab"] {
    display: flex;
    gap: var(--sp-2);
    max-width: 240px;
    padding: 0 2px 0 var(--sp-3);
    align-self: stretch;
    align-items: center;
    white-space: nowrap;
  }
  .name,
  .hint {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* Both shrink, the folder hint long before the name, so the name ends in
     an ellipsis inside the tab and never runs under the pin or close slot. */
  .name {
    min-width: 0;
    flex: 0 1 auto;
  }
  .hint {
    min-width: 0;
    flex: 0 1000 auto;
    font-size: var(--fs-ui);
    font-weight: 400;
    color: var(--text-2);
  }
  /* No browser padding: WebKit's 2px 6px 3px pushed the cross off the square's middle (owner, 2026-12-08). */
  .close {
    display: grid;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    margin-right: var(--sp-1);
    border-radius: var(--r-control);
    color: var(--text-2);
    opacity: 0;
  }
  /* A pinned tab always shows its pin: that is how it reads as pinned. */
  .tab.pinned .close {
    opacity: 1;
  }
  /* Chrome on demand: the close button shows on the active, pointed-at or keyboard-focused tab. */
  .tab.active .close,
  .tab:hover .close,
  .tab:has(:focus-visible) .close,
  .close.dirty {
    opacity: 1;
  }
  .close > span {
    display: grid;
  }
  /* Unsaved: a 6 px dot in the close slot, which turns into the close
     button while the tab is pointed at or has keyboard focus. */
  .close > .dot {
    width: 6px;
    height: 6px;
    border-radius: var(--r-pill);
    background: var(--text-2);
  }
  /* steady on hover: the dot and the cross swap inside the close square, whose size is fixed. */
  .close.dirty .x,
  .tab:hover .close.dirty .dot,
  .tab:has(:focus-visible) .close.dirty .dot {
    display: none;
  }
  /* steady on hover: as above. */
  .tab:hover .close.dirty .x,
  .tab:has(:focus-visible) .close.dirty .x {
    display: grid;
  }
  /* A pinned tab keeps its pin when unsaved; the dot moves to the slot's corner. */
  .tab.pinned .close {
    position: relative;
  }
  .tab.pinned .close.dirty .x {
    display: grid;
  }
  /* steady on hover: the dot lies over the pin's square, out of the flow. */
  .tab.pinned .close > .dot,
  .tab.pinned:hover .close.dirty .dot,
  .tab.pinned:has(:focus-visible) .close.dirty .dot {
    display: block;
    position: absolute;
    top: 2px;
    right: 2px;
    width: 5px;
    height: 5px;
  }
  @media (forced-colors: active) {
    .close > .dot {
      background: CanvasText;
    }
  }
  .close:hover {
    background: var(--s4);
    color: var(--text);
  }
  @media (forced-colors: active) {
    .tab.active {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
    .close {
      opacity: 1;
    }
  }
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--btn-gap);
    margin: 0;
    padding: var(--sp-2) var(--sp-4);
    background: var(--accent-soft);
    color: var(--text);
  }
  .confirm {
    padding: var(--sp-4) var(--sp-5);
    border: 0;
    border-radius: var(--radius);
    background: var(--s4);
    box-shadow: var(--card-shadow);
    color: var(--text);
  }
  .confirm::backdrop {
    background: var(--scrim);
  }
  .confirm p {
    margin: 0 0 var(--sp-4);
    overflow-wrap: anywhere;
  }
  .answers {
    display: flex;
    gap: var(--sp-2);
    justify-content: flex-end;
  }
  .confirm button {
    padding: var(--sp-1) var(--sp-3);
    border: 1px solid transparent;
    border-radius: var(--r-control);
    color: var(--text-2);
  }
  .confirm button:hover {
    background: var(--s3);
    color: var(--text);
  }
  .confirm button:first-child {
    background: var(--accent);
    color: var(--accent-ink);
    font-weight: 500;
  }
  @media (forced-colors: active) {
    .confirm {
      border: 1px solid CanvasText;
    }
  }
</style>
