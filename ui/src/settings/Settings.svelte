<script lang="ts">
// The Settings window over the app (Mod+, or the rail's gear), laid out like
// macOS System Settings: a search field and a list of panes in three groups,
// General, This project and Advanced, each with a quiet icon; the
// chosen pane beside them. A page under another (Rules under Safety) shows a
// way back to it. Each pane has a noun for a title, one line on what it does
// and one column of fields. Arrow keys move in the list; Escape or a click
// outside closes the window.
import { tick, untrack } from "svelte";
import AccessPane from "../access/AccessPane.svelte";
import { providers } from "../agents/providers.svelte";
import ComputerPane from "../computer/ComputerPane.svelte";
import ExtensionsPane from "../extensions/ExtensionsPane.svelte";
import { listCommands } from "../keys/commands";
import { listContextKeys } from "../keys/context-keys";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";
import type { CoreInfo } from "../lib/protocol";
import ThemesPane from "../look/ThemesPane.svelte";
import MachinesPane from "../machines/MachinesPane.svelte";
import KeysPane from "../network/KeysPane.svelte";
import NetworkPanel from "../network/NetworkPanel.svelte";
import PolicyPanel from "../policy/PolicyPanel.svelte";
import PhonePane from "../remote/PhonePane.svelte";
import SchedulesPane from "../schedules/SchedulesPane.svelte";
import { schedules } from "../schedules/schedules.svelte";
import ServersPanel from "../servers/ServersPanel.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import type { SettingsGroup } from "../shell/workspace.svelte";
import XcodeToolsField from "../simulator/XcodeToolsField.svelte";
import { loadScreenReader } from "../terminal/prefs";
import AgentsPane from "./AgentsPane.svelte";
import ArchiveField from "./ArchiveField.svelte";
import CopiesPane from "./CopiesPane.svelte";
import EditorPane from "./EditorPane.svelte";
import ExtrasPane from "./ExtrasPane.svelte";
import FoldersPane from "./FoldersPane.svelte";
import GeneralPane from "./GeneralPane.svelte";
import KeepChangesField from "./KeepChangesField.svelte";
import LevelRuleField from "./LevelRuleField.svelte";
import PaneLinks from "./PaneLinks.svelte";
import ProviderCard from "./ProviderCard.svelte";
import { findPanes, type PaneId, panesFor, settings } from "./panes.svelte";
import SetupPane from "./SetupPane.svelte";
import TrustPane from "./TrustPane.svelte";
import { settingsWindow } from "./window.svelte";

const { transport, workspace } = useOvra();
const names = providers(transport);
/** The Keyboard pane's group for the commands' shortcuts. */
const EVERYWHERE = "Everywhere";

// The project panes change one project: its name says which.
const projectLabel = $derived(`This project · ${workspace.project?.name ?? ""}`);

const scheduled = schedules(transport);
const panes = $derived(panesFor(!!workspace.project, scheduled.on === true));
/** What the search field holds; while it holds words, the list shows the panes that match. */
let query = $state("");
const found = $derived(query.trim() ? findPanes(panes, query) : null);
/**
 * The remembered pane, else the first there is (a project's pane with no project open).
 */
const pane = $derived(panes.find((p) => p.id === settings.pane) ?? panes[0]);
/** The list's rows: pages under another are reached from it. */
const listed = $derived(panes.filter((p) => !p.parent));
/** The row that stands for the pane shown: its own, or its parent's. */
const current = $derived(pane?.parent ?? pane?.id);
const parent = $derived(pane?.parent ? panes.find((p) => p.id === pane.parent) : undefined);
/** A group page's panes: the rows it opens them from. */
const under = $derived(
  // Access's own page links its pages itself.
  pane && !pane.parent && pane.id !== "access" ? panes.filter((p) => p.parent === pane.id) : [],
);

/** Skills and tools and the project's servers are sheets in the centre; Settings gives way to them. */
function openSheet(name: "catalog" | "servers"): void {
  settingsWindow.close(false);
  workspace.openSheet({ kind: "view", name });
}

/** A group page's row: its pane, or the Servers sheet. */
function openRow(id: PaneId): void {
  if (id === "servers") openSheet("servers");
  else choose(id);
}

// The workspace says which group lies over the window (spec 2.3).
$effect(() => {
  const group = (current ?? null) as SettingsGroup | null;
  untrack(() => (workspace.place.settings = group));
});
$effect(() => () => {
  workspace.place.settings = null;
});

let info = $state<CoreInfo | null>(null);
let screenReader = $state(loadScreenReader());

$effect(() =>
  untrack(() => {
    transport
      .call({ method: "info.get" })
      .then((reply) => (info = reply.data))
      .catch(() => (info = null));
  }),
);

/** What the Keyboard pane's filter keeps: words of a title, a key, or a place. */
let keyFilter = $state("");

/**
 * Every key, grouped by where it works: the commands' shortcuts work
 * everywhere unless they name a place, then the keys of one place, by place.
 */
const keyGroups = $derived.by(() => {
  void pane;
  const apple = isApple();
  const rows = [
    ...listCommands().flatMap((c) =>
      c.keys
        ? [
            {
              id: c.id,
              title: c.title,
              binding: c.keys,
              keys: formatShortcut(liveKeys(c.keys, inBrowserTab()), apple),
              where: c.where ?? EVERYWHERE,
            },
          ]
        : [],
    ),
    ...listContextKeys().map((k, i) => ({
      id: `${k.where}:${i}`,
      title: k.title,
      binding: k.keys,
      keys: formatShortcut(k.keys, apple),
      where: k.where,
    })),
  ];
  const wanted = keyFilter.trim().toLowerCase();
  const kept = wanted
    ? rows.filter((r) => [r.title, r.keys, r.where].some((text) => text.toLowerCase().includes(wanted)))
    : rows;
  const places = [...new Set(kept.map((r) => r.where))].sort((a, b) =>
    a === EVERYWHERE ? -1 : b === EVERYWHERE ? 1 : a.localeCompare(b),
  );
  return places.map((where) => ({ where, rows: kept.filter((r) => r.where === where) }));
});

/** Escape in a filter with text clears it; the next one closes Settings. */
function onFilterKeydown(event: KeyboardEvent): void {
  if (event.code !== "Escape" || !keyFilter) return;
  event.preventDefault();
  keyFilter = "";
}

/** In the search field: Escape clears it first, Return opens the first pane found, Down moves into the list. */
function onSearchKeydown(event: KeyboardEvent): void {
  if (event.code === "Escape" && query) {
    event.preventDefault();
    query = "";
  } else if (event.code === "Enter" && found?.[0]) {
    event.preventDefault();
    choose(found[0].id);
  } else if (event.code === "ArrowDown") {
    event.preventDefault();
    listBox?.querySelector<HTMLElement>("button")?.focus();
  }
}

let windowBox = $state<HTMLElement>();
/** The pane's fields are scrolled: a hairline sets the title apart from them. */
let scrolled = $state(false);
let body = $state<HTMLElement>();
// Another pane starts at its top.
$effect(() => {
  void pane?.id;
  untrack(() => {
    if (body) body.scrollTop = 0;
    scrolled = false;
  });
});
let listBox = $state<HTMLElement>();

/** Escape closes the window; Tab stays inside it. */
function onWindowKeydown(event: KeyboardEvent): void {
  if (event.code === "Escape" && !event.defaultPrevented) {
    event.preventDefault();
    settingsWindow.close();
  } else if (event.code === "Tab" && windowBox) {
    const stops = [
      ...windowBox.querySelectorAll<HTMLElement>(
        "button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), a[href], [tabindex='0']",
      ),
    ].filter((el) => el.offsetParent !== null || el === document.activeElement);
    const first = stops[0];
    const last = stops.at(-1);
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault();
      last?.focus();
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault();
      first?.focus();
    }
  }
}

/** Takes the focus the press that opened this pane left on nothing (its row went with the pane it was in). */
function keepFocus(el: HTMLElement): void {
  queueMicrotask(() => {
    if (!windowBox?.contains(document.activeElement)) el.focus();
  });
}

/** The search field takes the focus when the window opens, so typing finds a setting. */
function focusSearch(field: HTMLInputElement): void {
  field.focus();
}

async function run(id: string): Promise<void> {
  await listCommands()
    .find((c) => c.id === id)
    ?.run();
  screenReader = loadScreenReader();
}

function choose(id: PaneId): void {
  settings.pane = id;
  listFirst = false;
}

/** Narrower than this, Settings shows its page list first and each page full width (Paper round, item 2). */
const ONE_COLUMN_BELOW = 720;
let narrow = $state(typeof matchMedia === "function" && matchMedia(`(max-width: ${ONE_COLUMN_BELOW}px)`).matches);
/** In one column: the page list shows, not a page. */
let listFirst = $state(true);
$effect(() => {
  if (typeof matchMedia !== "function") return;
  const query = matchMedia(`(max-width: ${ONE_COLUMN_BELOW}px)`);
  const update = (): void => {
    narrow = query.matches;
  };
  query.addEventListener("change", update);
  return () => query.removeEventListener("change", update);
});
const showList = $derived(!narrow || listFirst);
const showPane = $derived(!narrow || !listFirst);

/** Back from a page to the page list, in one column; the open page's row takes the focus. */
function backToList(): void {
  listFirst = true;
  void tick().then(() => listBox?.querySelector<HTMLElement>('[aria-current="page"]')?.focus());
}

function onListKeydown(event: KeyboardEvent): void {
  const moves: Record<string, number> = { ArrowDown: 1, ArrowUp: -1 };
  const shown = found ?? listed;
  const at = shown.findIndex((p) => p.id === (event.target as HTMLElement).dataset.pane);
  const next =
    event.code === "Home"
      ? shown[0]
      : event.code === "End"
        ? shown.at(-1)
        : event.code in moves
          ? shown[Math.max(0, Math.min(shown.length - 1, at + (moves[event.code] ?? 0)))]
          : undefined;
  if (!next) return;
  event.preventDefault();
  choose(next.id);
  (event.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-pane=${next.id}]`)?.focus();
}
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={() => settingsWindow.close()}></div>
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="window"
  class:narrow
  role="dialog"
  aria-modal="true"
  aria-label="Settings"
  data-commands="settings. palette."
  data-testid="settings"
  tabindex="-1"
  bind:this={windowBox}
  onkeydown={onWindowKeydown}
>
  <!-- As in the Claude app: the window's own title bar, its close at the end. -->
  <div class="top">
    <span class="top-title">Settings</span>
    <button
      type="button"
      class="close"
      aria-label="Close settings"
      title="Close (Escape)"
      aria-keyshortcuts="Escape"
      onclick={() => settingsWindow.close()}><Icon name="close" /></button
    >
  </div>
  <!-- Not a landmark: inside the dialog the pane list is its nav. -->
  {#if showList}
  <div class="side">
    <div class="find"><Icon name="search" small /><input
      type="search"
      class="search"
      bind:value={query}
      placeholder="Search"
      aria-label="Search settings"
      aria-controls="settings-panes"
      autocomplete="off"
      spellcheck="false" autocorrect="off"
      onkeydown={onSearchKeydown}
      {@attach focusSearch}
      data-testid="settings-search"
    /></div>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <nav id="settings-panes" aria-label="Settings panes" onkeydown={onListKeydown} bind:this={listBox}>
      {#snippet row(item: (typeof panes)[number])}
        <li>
          <button
            type="button"
            data-pane={item.id}
            aria-current={item.id === current ? "page" : undefined}
            tabindex={item.id === (found?.[0]?.id ?? current) ? 0 : -1}
            onclick={() => choose(item.id)}
            ><span class="tile"><Icon name={item.icon} small /></span
            ><span class="name">{item.title}</span></button
          >
        </li>
      {/snippet}
      {#if !found}
        <ul>
          <!-- A list holds only its items: the rule between groups is drawn, not read. -->
          {#each listed as item (item.id)}{@render row(item)}{#if item.id === "access" || item.id === "extras"}<li
                class="rule"
                aria-hidden="true"
              ></li>{/if}{/each}
        </ul>
      {:else if found}
        {#if found.length > 0}
          <ul>
            {#each found as item (item.id)}{@render row(item)}{/each}
          </ul>
        {:else}
          <p class="none" role="status">No settings match “{query.trim()}”.</p>
        {/if}
      {/if}
    </nav>
  </div>
  {/if}
    {#if pane && showPane}
      <section class="pane" aria-labelledby="settings-pane-title" data-testid={`settings-${pane.id}`}>
        <!-- The title stays in place; only the fields under it scroll. -->
        <header class="head" class:scrolled>
          {#if settings.sub}
            {@const sub = settings.sub}
            <!-- Opened by a press in the pane: the focus moves here, so Escape still closes the window. -->
            <button type="button" class="back" onclick={() => sub.back()} {@attach (el) => el.focus()} data-testid="settings-back"
              ><Icon name="chevron-left" small />{pane.title}</button
            >
            <h2 id="settings-pane-title" class="title">
              {sub.title}{#if sub.detail}{" "}<span class="detail">{sub.detail}</span>{/if}
            </h2>
          {:else}
            {#if parent}
              <!-- Opened by a row of its parent pane, which is gone now: the focus comes here, so Escape still closes the window. -->
              <button type="button" class="back" onclick={() => choose(parent.id)} {@attach keepFocus} data-testid="settings-back"
                ><Icon name="chevron-left" small />{parent.title}</button
              >
            {:else if narrow}
              <button type="button" class="back" onclick={backToList} data-testid="settings-back"
                ><Icon name="chevron-left" small />Settings</button
              >
            {/if}
            <h2 id="settings-pane-title" class="title">{pane.title}</h2>
          {/if}
        </header>
        <div class="body" bind:this={body} onscroll={(e) => (scrolled = e.currentTarget.scrollTop > 0)}>
        {#if pane.id === "access"}
          <AccessPane />
        {:else if pane.id === "trust"}
          <TrustPane />
        {:else if pane.id === "themes"}
          <ThemesPane />
        {:else if pane.id === "editor"}
          <div class="box"><EditorPane /></div>
        {:else if pane.id === "general"}
          <GeneralPane />
        {:else if pane.id === "extras"}
          <ExtrasPane />
        {:else if pane.id === "copies"}
          <CopiesPane />
        {:else if pane.id === "computer"}
          <ComputerPane />
        {:else if pane.id === "agents"}
          <div class="box">
            <AgentsPane />
            {#each (names.list ?? []).filter((p) => p.id !== "claude") as other (other.id)}
              <ProviderCard id={other.id} />
            {/each}
          </div>
          <div class="box">
            <LevelRuleField />
            <KeepChangesField />
            <ArchiveField />
            <XcodeToolsField />
            {#if workspace.project}
              <p class="field">
                <span>Skills and tools</span>
                <button type="button" class="btn sm" onclick={() => openSheet("catalog")} data-testid="open-skills"
                  >Open for this project</button
                >
              </p>
            {/if}
          </div>
        {:else if pane.id === "setup"}
          <SetupPane />
        {:else if pane.id === "rules"}
          <PolicyPanel />
        {:else if pane.id === "folders"}
          <FoldersPane />
        {:else if pane.id === "network"}
          <NetworkPanel />
        {:else if pane.id === "keys"}
          <KeysPane />
        {:else if pane.id === "servers"}
          <ServersPanel />
        {:else if pane.id === "schedules"}
          <SchedulesPane />
        {:else if pane.id === "extensions"}
          <ExtensionsPane />
        {:else if pane.id === "phone"}
          <PhonePane />
        {:else if pane.id === "machines"}
          <MachinesPane />
        {:else if pane.id === "keyboard"}
          <input
            type="search"
            class="filter"
            bind:value={keyFilter}
            placeholder="Filter"
            aria-label="Filter shortcuts"
            autocomplete="off"
            spellcheck="false" autocorrect="off"
            onkeydown={onFilterKeydown}
            data-testid="keys-filter"
          />
          {#each keyGroups as group, i (group.where)}
            <h3 class="keys-group" id={`settings-keys-${i}`}>{group.where}</h3>
            <table aria-labelledby={`settings-keys-${i}`}>
              <tbody>
                {#each group.rows as shortcut (shortcut.id)}
                  <tr data-command={shortcut.id} data-keys={shortcut.binding}
                    ><td>{shortcut.title}</td><td><kbd>{shortcut.keys}</kbd></td></tr
                  >
                {/each}
              </tbody>
            </table>
          {:else}
            <p class="note">No shortcut matches “{keyFilter.trim()}”.</p>
          {/each}
          <p class="note">Shortcuts work on any keyboard layout.</p>
        {:else if pane.id === "accessibility"}
          <div class="box">
          <label class="check">
            <input
              type="checkbox"
              checked={screenReader}
              onchange={() => void run("terminal.screen_reader")}
              data-testid="screen-reader"
            />
            Read terminal output to a screen reader
          </label>
          </div>
        {:else if pane.id === "about"}
          <div class="box">
          <p class="field">
            <span>Version</span><strong data-testid="about-version">{info ? `${info.name} ${info.version}` : "…"}</strong>
          </p>
          {#if info}<p class="field"><span>Mode</span><strong>{info.mode}</strong></p>{/if}
          <p class="note">Icons from Lucide, under the ISC license.</p>
          </div>
        {/if}
        <PaneLinks panes={under.filter((p) => p.group !== "project")} onopen={openRow} />
        <PaneLinks panes={under.filter((p) => p.group === "project")} onopen={openRow} label={projectLabel} />
        </div>
      </section>
    {/if}
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 90;
    background: var(--scrim);
    animation: fade var(--dur-2) var(--ease-out);
  }
  .window {
    position: fixed;
    inset: 0;
    z-index: 91;
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr);
    width: min(880px, calc(100vw - 48px));
    height: min(640px, calc(100vh - 64px));
    margin: auto;
    overflow: hidden;
    background: var(--s2);
    border-radius: var(--r-lg);
    box-shadow: var(--shadow);
    animation: rise var(--dur-3) var(--ease-out);
  }
  .window:focus {
    outline: none;
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-height: 0;
    padding: var(--sp-3) var(--sp-2) var(--sp-3) var(--sp-3);
    background: var(--s1);
    border-right: 1px solid var(--separator);
  }
  .close {
    display: grid;
    place-items: center;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .close:hover {
    color: var(--text);
    background: var(--s3);
  }
  .find {
    position: relative;
    flex: none;
    color: var(--text-3);
  }
  .find :global(.icon) {
    position: absolute;
    top: calc((var(--ctl) - 16px) / 2);
    left: var(--sp-2);
    pointer-events: none;
  }
  .search {
    box-sizing: border-box;
    width: 100%;
    height: var(--ctl);
    padding: 0 var(--sp-2) 0 calc(var(--sp-2) * 2 + var(--sp-4));
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  nav {
    flex: 1;
    min-height: 0;
    margin-right: calc(-1 * var(--sp-2));
    padding-right: var(--sp-2);
    padding-bottom: var(--scroll-end);
    overflow-y: auto;
  }
  .none {
    margin: var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  nav button {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: 100%;
    height: var(--row);
    padding: 0 var(--sp-2);
    font: var(--t-small);
    text-align: left;
    color: var(--text);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  nav button:hover {
    background: var(--s3);
  }
  /* The chosen pane: a soft fill, as quiet as the rest (no solid accent). */
  nav button[aria-current="page"] {
    font-weight: 600;
    background: var(--accent-soft);
  }
  /* One colour for every icon; the chosen pane's takes the accent. */
  .tile {
    display: grid;
    flex: none;
    place-items: center;
    width: 20px;
    height: 20px;
    color: var(--text-2);
  }
  nav button[aria-current="page"] .tile {
    color: var(--accent);
  }
  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  /* Calm motion: the window rises 6 px from 97 % as the scrim fades in. */
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(6px) scale(0.97);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .scrim,
    .window {
      animation: none;
    }
  }
  /* The pane: its title on top, still; its fields scroll under it. */
  .pane {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  /* Back and the title share one line, as on iOS and in System Settings. */
  .head {
    display: flex;
    flex: none;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-5) var(--sp-6) var(--sp-4);
    border-bottom: 1px solid transparent;
    transition: border-color var(--dur-1) var(--ease-out);
  }
  .head.scrolled {
    border-bottom-color: var(--separator);
  }
  .body {
    flex: 1;
    min-height: 0;
    padding: var(--sp-1) var(--sp-6) var(--scroll-end);
    overflow-y: auto;
    /* One text size for every pane: 14 px, titles and captions apart. */
    font: var(--t-small);
    /* Room for the cards' 1 px hairline and the focus rings at the edges. */
    scroll-padding-top: var(--sp-4);
  }
  .body > :global(*) {
    max-width: 600px;
  }
  /* A group of fields on one inset card, as in System Settings; the panes
     in their own files use the same class. */
  .body :global(.box) {
    display: flex;
    flex-direction: column;
    gap: var(--sp-4);
    padding: var(--sp-4);
    font: var(--t-small);
    background: var(--s1);
    border-radius: var(--r-lg);
    box-shadow: 0 0 0 1px var(--separator);
  }
  .body :global(.box + .box) {
    margin-top: var(--sp-4);
  }
  /* On a card the card's gap spaces the rows. */
  .body :global(.box > .field),
  .body :global(.box > .note) {
    margin: 0;
  }
  .back {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    flex: none;
    margin: 0 0 0 calc(-1 * var(--sp-2));
    padding: var(--sp-1) var(--sp-2) var(--sp-1) var(--sp-1);
    font: var(--t-small);
    color: var(--text-2);
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  .back:hover {
    color: var(--text);
    background: var(--s3);
  }
  .title {
    flex: 1;
    min-width: 0;
    margin: 0;
    overflow: hidden;
    font: var(--t-title2);
    letter-spacing: -0.02em;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .detail {
    font-weight: 400;
    color: var(--text-2);
  }
  .field {
    display: flex;
    gap: var(--sp-3);
    max-width: 480px;
    margin: 0 0 var(--sp-2);
  }
  .field span {
    min-width: 160px;
    color: var(--text-2);
  }
  .field strong {
    font-weight: 500;
  }
  .note {
    margin: var(--sp-3) 0 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  table {
    width: 100%;
    max-width: 480px;
    border-collapse: collapse;
  }
  .filter {
    box-sizing: border-box;
    width: 100%;
    max-width: 480px;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  .keys-group {
    margin: var(--sp-4) 0 var(--sp-1);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  td {
    height: var(--row);
    padding: 0 var(--sp-2) 0 0;
  }
  td + td {
    text-align: right;
  }
  kbd {
    font: var(--t-caption);
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
  }
  /* Settings laid out as the Claude app's: a title bar across
     the window with the close at its end, the sections on the left in
     groups split by a rule, and on the right plain rows (a name and a grey
     line on the left, the control on the right) split by hairlines, with
     no cards inside the window. */
  .window {
    grid-template-columns: calc(var(--sp-16) * 4 - var(--sp-4)) minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
    width: min(calc(var(--sp-16) * 15), calc(100vw - var(--sp-8)));
    height: min(calc(var(--sp-12) * 15), calc(100vh - var(--sp-8)));
    background: var(--s1);
    border-radius: var(--r-lg);
  }
  /* One column (narrow window or 200% zoom): the list or a page, full width. */
  .window.narrow {
    grid-template-columns: minmax(0, 1fr);
  }
  .window.narrow .side {
    border-right: 0;
  }
  .top {
    display: flex;
    grid-column: 1 / -1;
    align-items: center;
    justify-content: space-between;
    min-height: calc(var(--sp-12) + var(--sp-2));
    padding: 0 var(--sp-3) 0 var(--pad-dialog);
    border-bottom: 1px solid var(--separator);
  }
  .top-title {
    font: var(--t-title3);
  }
  .top .close {
    width: var(--ctl);
    height: var(--ctl);
  }
  .window .side {
    gap: var(--sp-1);
    padding: var(--pad-dialog) var(--sp-3);
    background: var(--s1);
    border-right: 1px solid var(--separator);
  }
  .window .find {
    margin: 0 0 var(--sp-3);
  }
  .window nav button {
    gap: var(--sp-3);
    height: var(--sp-10);
    padding: 0 var(--sp-3);
    font: var(--t-body);
    border-radius: var(--r-sm);
  }
  .window nav button[aria-current="page"] {
    font-weight: 400;
    background: var(--s3);
    /* The fill alone is about 1.15:1: the ring says which page is open. */
    box-shadow: inset 0 0 0 1px var(--ctl-edge);
  }
  .window nav button[aria-current="page"] .tile {
    color: var(--text);
  }
  .rule {
    height: 1px;
    margin: var(--sp-3) var(--sp-3);
    background: var(--separator);
  }
  .window .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-2);
    padding: var(--pad-dialog) var(--pad-dialog) var(--sp-2);
  }
  .window .head .back {
    flex-basis: 100%;
    margin: 0 0 0 calc(-1 * var(--sp-1));
    justify-content: flex-start;
  }
  .window .title {
    font: var(--t-title3);
    letter-spacing: 0;
  }
  .window .body {
    padding: 0 var(--pad-dialog) var(--scroll-end);
    font: var(--t-body);
  }
  .window .body > :global(*) {
    max-width: none;
  }
  /* A group of fields is an island of rows (Settings B, owner's pick,
     2026-12-02): `--s2`, `--r-md`, each row at least 44 px, a hairline
     between rows. A component that holds several rows draws its own
     hairlines between them (ArchiveField). */
  .window .body :global(.box) {
    gap: 0;
    padding: 0 var(--box-pad);
    font: var(--t-body);
    background: var(--s2);
    border-radius: var(--r-box);
    box-shadow: none;
  }
  .window .body :global(.box > *) {
    box-sizing: border-box;
    min-height: var(--box-row);
    margin: 0;
    padding: var(--sp-2) 0;
  }
  .window .body :global(.box .btn:not(.icon, .quiet)) {
    min-width: var(--btn-min);
  }
  .window .body :global(.box > * + *) {
    border-top: 1px solid var(--separator);
  }
  .window .body :global(.box + .box) {
    margin-top: var(--sp-4);
  }
  /* A row: its name and one short line on the left, its control at the end. */
  .window .body :global(.xrow) {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: 0 var(--sp-4);
  }
  .window .body :global(.xrow > .text) {
    display: flex;
    flex-direction: column;
  }
  .window .body :global(.xrow > .error) {
    grid-column: 1 / -1;
    margin: 0;
    color: var(--danger);
  }
  .window .body :global(.hint) {
    margin: 0;
    font: var(--t-caption);
    font-weight: 400;
    color: var(--text-2);
  }
  .window .body :global(h3) {
    margin: var(--sp-4) 0 0;
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .window .body :global(h3 + .box) {
    margin-top: var(--sp-2);
  }
  /* A row: its name on the left in the text colour, its value or control at the end. */
  .window .body :global(.field) {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-4);
    max-width: none;
    min-height: var(--ctl);
  }
  .window .body :global(.field > span:first-child) {
    min-width: 0;
    color: var(--text);
  }
  .window .body :global(*) {
    max-width: none;
  }
  /* An on/off setting: its name on the left, a switch at the end of the row,
     wherever the pane put the switch in the label. */
  .window .body :global(label:has(> input[role="switch"])) {
    display: flex;
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-4);
    min-height: var(--ctl);
  }
  .window .body :global(input[type="checkbox"][role="switch"]) {
    order: 1;
    flex: none;
    width: var(--sp-10);
    height: var(--sp-6);
    margin: 0;
    appearance: none;
    background: var(--sel) radial-gradient(circle at 12px 50%, var(--text-2) 7px, transparent 7.5px) no-repeat;
    border-radius: var(--r-pill);
    box-shadow: inset 0 0 0 1px var(--text-3);
    cursor: pointer;
    transition: background-color var(--dur-1) var(--ease-out);
  }
  /* The knob slides only where motion is welcome; reduced, it jumps. */
  @media (prefers-reduced-motion: no-preference) {
    .window .body :global(input[type="checkbox"][role="switch"]) {
      transition:
        background-color var(--dur-1) var(--ease-out),
        background-position var(--dur-1) var(--ease-out);
    }
  }
  .window .body :global(input[type="checkbox"][role="switch"]:checked) {
    background: var(--accent) radial-gradient(circle at 28px 50%, var(--accent-ink) 7px, transparent 7.5px) no-repeat;
    box-shadow: none;
  }
  .window .body :global(input[type="checkbox"][role="switch"]:disabled) {
    opacity: 0.5;
  }
  .window .body :global(.note) {
    color: var(--text-2);
    font: var(--t-small);
  }
  @media (forced-colors: active) {
    .window {
      outline: 1px solid CanvasText;
    }
    nav button[aria-current="page"] {
      outline: 2px solid Highlight;
      outline-offset: -2px;
    }
    .window .body :global(.box) {
      border: 1px solid CanvasText;
    }
  }
</style>
