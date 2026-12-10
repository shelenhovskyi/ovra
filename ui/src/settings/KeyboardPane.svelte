<script lang="ts">
// Settings > Keyboard: every key, grouped by where it works, with a filter.
// A command's keys change in place: Change… listens for the new keys, a
// clash with another command offers to swap them, and Reset (on changed
// rows) and Reset all bring the defaults back. Keys a place handles itself
// are listed only.
import { tick } from "svelte";
import { keyBindings } from "../keys/bindings.svelte";
import { defaultKeys, listCommands } from "../keys/commands";
import { listContextKeys } from "../keys/context-keys";
import { keptKeys, rebindable, recordedKeys, sameKeys } from "../keys/record";
import { formatShortcut, inBrowserTab, isApple, liveKeys } from "../keys/shortcut";

/** The pane's group for the commands' shortcuts. */
const EVERYWHERE = "Everywhere";
const apple = isApple();
const browser = inBrowserTab();

/** What the filter keeps: words of a title, a key, or a place. */
let keyFilter = $state("");
/** The command whose new keys are being listened for. */
let recording = $state<string | null>(null);
/** Keys that are another command's: swap them or keep both as they were. */
let clash = $state<{ id: string; keys: string; other: string; title: string } | null>(null);
/** Pressed keys that stay the system's, said in the row that listens. */
let refused = $state<string | null>(null);
let recorder = $state<HTMLButtonElement>();
let box = $state<HTMLElement>();

type Row = { id: string; title: string; binding: string; keys: string; where: string; command: boolean };

/**
 * Every key, grouped by where it works: the commands' shortcuts work
 * everywhere unless they name a place, then the keys of one place, by place.
 */
const keyGroups = $derived.by(() => {
  const rows: Row[] = [
    ...listCommands().flatMap((c) =>
      c.keys
        ? [
            {
              id: c.id,
              title: c.title,
              binding: c.keys,
              keys: formatShortcut(liveKeys(c.keys, browser), apple),
              where: c.where ?? EVERYWHERE,
              command: rebindable(c.keys, apple),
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
      command: false,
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

$effect(() => {
  if (recording) recorder?.focus();
});

/** Ends listening or a clash; the focus goes back to the row's Change…. */
function done(id: string): void {
  recording = null;
  refused = null;
  clash = null;
  void tick().then(() => box?.querySelector<HTMLElement>(`tr[data-command="${CSS.escape(id)}"] .change`)?.focus());
}

function record(event: KeyboardEvent, id: string): void {
  if (event.code === "Tab" && !event.ctrlKey && !event.metaKey && !event.altKey) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.code === "Escape") {
    done(id);
    return;
  }
  const keys = recordedKeys(event, apple);
  if (!keys) return;
  if (keptKeys(keys, apple)) {
    refused = `${formatShortcut(keys, apple)} stays the system's.`;
    return;
  }
  const other = listCommands().find((c) => c.id !== id && c.keys && sameKeys(liveKeys(c.keys, browser), keys, apple));
  if (other?.keys) {
    recording = null;
    refused = null;
    clash = { id, keys, other: other.id, title: other.title };
    return;
  }
  keyBindings.set(id, keys, defaultKeys(id));
  done(id);
}

/** Gives the clashing command the keys this one had. */
function swap(): void {
  if (!clash) return;
  const { id, keys, other } = clash;
  const had = listCommands().find((c) => c.id === id)?.keys;
  keyBindings.set(id, keys, defaultKeys(id));
  if (had) keyBindings.set(other, had, defaultKeys(other));
  done(id);
}
</script>

<input
  type="search"
  class="filter"
  bind:value={keyFilter}
  placeholder="Filter"
  aria-label="Filter shortcuts"
  autocomplete="off"
  spellcheck="false"
  autocorrect="off"
  onkeydown={onFilterKeydown}
  data-testid="keys-filter"
/>
<div bind:this={box}>
  {#each keyGroups as group, i (group.where)}
    <h3 class="keys-group" id={`settings-keys-${i}`}>{group.where}</h3>
    <table aria-labelledby={`settings-keys-${i}`}>
      <tbody>
        {#each group.rows as row (row.id)}
          <tr data-command={row.id} data-keys={row.binding}>
            <td>{row.title}</td>
            <td class="keys">
              {#if recording === row.id}
                <button
                  type="button"
                  class="btn sm recording"
                  bind:this={recorder}
                  data-page-keys="acvxz"
                  aria-label="Press the new keys for {row.title}, Escape to cancel"
                  onkeydown={(e) => record(e, row.id)}
                  onblur={() => (recording = null)}
                  data-testid="keys-record">{refused ?? "Press keys…"}</button
                >
              {:else if clash?.id === row.id}
                <span class="clash" role="alert"
                  >{formatShortcut(clash.keys, apple)} already runs “{clash.title}”.</span
                >
                <button type="button" class="btn sm" onclick={swap} data-testid="keys-swap">Swap</button>
                <button type="button" class="btn sm" onclick={() => done(row.id)}>Cancel</button>
              {:else}
                {#if row.command}
                  {#if keyBindings.get(row.id) !== undefined}
                    <button
                      type="button"
                      class="btn sm quiet"
                      aria-label="Reset {row.title}"
                      onclick={() => keyBindings.reset(row.id)}
                      data-testid="keys-reset">Reset</button
                    >
                  {/if}
                  <button
                    type="button"
                    class="btn sm quiet change"
                    aria-label="Change {row.title}"
                    onclick={() => {
                      clash = null;
                      recording = row.id;
                    }}
                    data-testid="keys-change">Change…</button
                  >
                {/if}
                <kbd>{row.keys}</kbd>
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="note">No shortcut matches “{keyFilter.trim()}”.</p>
  {/each}
</div>
{#if keyBindings.changed}
  <button type="button" class="btn sm reset-all" onclick={() => keyBindings.resetAll()} data-testid="keys-reset-all"
    >Reset all</button
  >
{/if}
<p class="note">Shortcuts work on any keyboard layout.</p>

<style>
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
  .keys {
    text-align: right;
    white-space: nowrap;
  }
  kbd {
    font: var(--t-caption);
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
  }
  /* Change… shows on the row the pointer or the focus is on. */
  .change {
    opacity: 0;
  }
  tr:hover .change,
  tr:focus-within .change {
    opacity: 1;
  }
  .recording {
    color: var(--accent);
  }
  .clash {
    font: var(--t-small);
    color: var(--text-2);
  }
  .reset-all {
    margin-top: var(--sp-3);
  }
</style>
