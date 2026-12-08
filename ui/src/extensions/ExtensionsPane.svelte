<script lang="ts">
// Settings > Extras > Extensions (docs/specs/extensions.md, ADR 0031): a
// row per extension with its switch, the extension's page, and "Add from
// folder…". Picking a folder shows what it brings; pressing Add is the
// consent. An update that brings nothing more is added at once. What an
// extension says is shown as plain text, never as HTML. Without a sandbox,
// an extension's programs run only with its "Run without the sandbox"; so does
// a background command where the sandbox cannot hold one (macOS, Windows).
import { tick, untrack } from "svelte";
import { thisComputer } from "../access/here.svelte";
import UndoLine from "../kit/UndoLine.svelte";
import type { ExtInspected, ExtRow } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { openSettings } from "../settings/commands";
import { settings } from "../settings/panes.svelte";
import { useOvra } from "../shell/context";
import FolderBrowser from "../tree/FolderBrowser.svelte";
import ExtSettings from "./ExtSettings.svelte";
import { FolderInspector } from "./folder-inspector.svelte";
import { parts, sentence } from "./said";

const { transport, workspace } = useOvra();
/** With the sandbox on, only a background command can need the choice: that sandbox cannot hold it. */
const computer = thisComputer(transport);

let rows = $state<ExtRow[] | null>(null);
/** The extension whose page is shown. */
let shown = $state<string | null>(null);
/** A folder read and waiting for Add, with "Run without the sandbox" as set there. */
let picked = $state<{ folder: string; seen: ExtInspected; unsandboxed: boolean } | null>(null);
/** "Replaces CSV table 1.2.0 with 1.3.0" after a quiet update. */
let replaced = $state<string | null>(null);
let removed = $state<{ id: string; name: string } | null>(null);
let error = $state<string | null>(null);
let browsing = $state(false);

const project = $derived(workspace.project?.id);
const page = $derived(rows?.find((r) => r.id === shown));
const pageName = $derived(page?.name);
const pageVersion = $derived(page?.version);
let list = $state<HTMLElement>();

// Settings titles the page and leads back from it.
$effect(() => {
  if (pageName === undefined) return;
  settings.sub = { title: pageName, detail: pageVersion, back };
  return () => {
    settings.sub = null;
  };
});

function open(row: ExtRow): void {
  shown = row.id;
}

/** Back to the list, with the focus on the row the page was opened from. */
async function back(): Promise<void> {
  const was = shown;
  shown = null;
  await tick();
  for (const button of list?.querySelectorAll<HTMLElement>("[data-ext] .open") ?? []) {
    if (button.parentElement?.dataset.ext === was) button.focus();
  }
}

function message(err: unknown): string {
  return sentence(err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err));
}

async function load(): Promise<void> {
  try {
    rows = (await transport.call({ method: "ext.list", params: project ? { project } : {} })).data;
  } catch (err) {
    error = message(err);
  }
}

$effect(() => {
  void project;
  untrack(() => void load());
});
$effect(() =>
  transport.onEvent((event) => {
    if (event.type === "ext.changed") void load();
  }),
);

/** Runs a change; a refusal shows, and the list is read again so switches match. */
async function act(run: () => Promise<unknown>): Promise<boolean> {
  error = null;
  try {
    await run();
    return true;
  } catch (err) {
    error = message(err);
    void load();
    return false;
  }
}

/** Reads the folder the person chose; returns why it cannot be added, or null. */
async function inspect(folder: string): Promise<string | null> {
  picked = null;
  replaced = null;
  removed = null;
  try {
    const seen = (await transport.call({ method: "ext.inspect", params: { folder } })).data;
    if (seen.asks) {
      picked = { folder, seen, unsandboxed: false };
      return null;
    }
    await transport.call({ method: "ext.add", params: { folder, hash: seen.hash } });
    replaced = `Replaces ${seen.name} ${seen.replaces ?? ""} with ${seen.version}`;
    return null;
  } catch (err) {
    return message(err);
  }
}

const inspector = new FolderInspector(transport, inspect);

async function pick(): Promise<void> {
  error = null;
  if (!transport.pickFolder) {
    browsing = true;
    return;
  }
  try {
    const folder = await transport.pickFolder();
    if (folder) error = await inspect(folder);
  } catch (err) {
    error = message(err);
  }
}

async function add(): Promise<void> {
  if (!picked) return;
  const { folder, seen } = picked;
  const unsandboxed = seen.needs_sandbox && picked.unsandboxed ? { unsandboxed: true } : {};
  if (await act(() => transport.call({ method: "ext.add", params: { folder, hash: seen.hash, ...unsandboxed } })))
    picked = null;
}

async function remove(row: ExtRow): Promise<void> {
  if (await act(() => transport.call({ method: "ext.remove", params: { id: row.id } }))) {
    shown = null;
    removed = { id: row.id, name: row.name };
  }
}

async function undo(): Promise<void> {
  const was = removed;
  if (was && (await act(() => transport.call({ method: "ext.undo_remove", params: { id: was.id } })))) removed = null;
}

async function setUnsandboxed(row: ExtRow, on: boolean): Promise<void> {
  await act(() => transport.call({ method: "ext.set_unsandboxed", params: { id: row.id, on } }));
}

/** "Off in this project", inverted: `on` is whether it is on here. */
async function setHere(row: ExtRow, on: boolean): Promise<void> {
  const here = project;
  if (here) await act(() => transport.call({ method: "ext.set_here", params: { id: row.id, project: here, on } }));
}

/** The row's one line: what it brings, or why it is off. */
function line(row: ExtRow): string {
  if (row.state === "unreadable") return row.problem ?? "";
  if (row.state === "changed") return "Its files changed since it was added. Add it again to turn it on.";
  return row.sentences[0] ?? row.description;
}
</script>

{#snippet said(text: string)}{#each parts(text) as part, i (i)}{#if part.code}<code>{part.text}</code
      >{:else}{part.text}{/if}{/each}{/snippet}

{#snippet brings(sentences: string[], description: string)}
  <ul class="sentences" data-testid="ext-sentences">
    {#each sentences as sentence, i (i)}<li>{@render said(sentence)}</li>{/each}
  </ul>
  {#if description}<p class="own" data-testid="ext-description">{description}</p>{/if}
{/snippet}

<!-- Without a sandbox an extension's programs run only by this choice; the risk is said where it is made. -->
{#snippet runWithout(checked: boolean, wide: boolean, change: (on: boolean) => void)}
  <div class="xrow">
    <label class="text" for="ext-unsandboxed">Run without the sandbox</label>
    <input
      id="ext-unsandboxed"
      type="checkbox"
      role="switch"
      {checked}
      data-testid="ext-unsandboxed"
      onchange={(e) => change(e.currentTarget.checked)}
    />
  </div>
  <p class="note" data-testid="ext-needs-sandbox">
    {#if computer.known && computer.here.sandbox}The sandbox can't hold background commands on this system yet.{/if}
    {wide
      ? "Its program runs with your rights: it can read and change your files, .env included, and reach any site."
      : "Its programs run with your rights: they can read and change your files, .env included, and use the network."}
    {#if computer.known && !computer.here.sandbox}
      Or turn on the sandbox in <button type="button" class="link" onclick={() => openSettings("access")}>Access</button>.
    {/if}
  </p>
{/snippet}

{#if page}
  {@const ext = page}
  <div class="box" data-testid="ext-page">
    {#if page.state === "ready"}
      {@render brings(page.sentences, page.description)}
      {#if page.needs_sandbox}
        {@render runWithout(page.unsandboxed, !!page.background, (on) => void setUnsandboxed(ext, on))}
      {/if}
      {#if page.screens_off}
        <p class="note" data-testid="ext-screens-off">
          {page.screens_off === "app" ? "Screens work in the Ovra app." : "Screens are not ready on this system yet."}
        </p>
      {/if}
      {#if page.settings?.length}<ExtSettings id={page.id} fields={page.settings} />{/if}
    {:else}
      <p class="note">{line(page)}</p>
    {/if}
    {#if project && page.state === "ready"}
      <div class="xrow">
        <label class="text" for="ext-off-here">Off in this project</label>
        <input
          id="ext-off-here"
          type="checkbox"
          role="switch"
          checked={page.off_here}
          data-testid="ext-off-here"
          onchange={(e) => void setHere(ext, !e.currentTarget.checked)}
        />
      </div>
    {/if}
    <p class="field">
      <span></span>
      <button type="button" class="btn danger sm" onclick={() => void remove(ext)} data-testid="ext-remove"
        >Remove</button
      >
    </p>
  </div>
{:else}
  {#if picked}
    {@const seen = picked.seen}
    <h3 class="title">{seen.name} <span class="version">{seen.version}</span></h3>
    <div class="box" data-testid="ext-picked">
      {@render brings(seen.sentences, seen.description)}
      {#if seen.needs_sandbox}
        {@render runWithout(picked.unsandboxed, !!seen.background, (on) => {
          if (picked) picked.unsandboxed = on;
        })}
      {/if}
      <p class="field">
        <span></span>
        <span class="actions">
          <button type="button" class="btn quiet sm" onclick={() => (picked = null)}>Cancel</button>
          <button type="button" class="btn primary sm" onclick={() => void add()} data-testid="ext-add">Add</button>
        </span>
      </p>
    </div>
  {/if}
  {#if replaced}<p class="note" role="status" data-testid="ext-replaced">{replaced}</p>{/if}
  {#if removed}
    <div class="note" data-testid="ext-removed">
      <UndoLine text="{removed.name} removed." onundo={() => void undo()} />
    </div>
  {/if}
  {#if rows && rows.length > 0}
    <div class="box" data-testid="ext-rows" bind:this={list}>
      {#each rows as row (row.id)}
        <div class="xrow" data-ext={row.id}>
          <button type="button" class="text open" onclick={() => open(row)}
            ><span class="name">{row.name}</span><span class="hint"
              >{#if row.state === "ready" && !row.sentences[0]}{row.description}{:else}{@render said(line(row))}{/if}</span
            ></button
          >
          <input
            type="checkbox"
            role="switch"
            aria-label={row.name}
            checked={row.on}
            disabled={row.state !== "ready"}
            onchange={(e) => {
              const on = e.currentTarget.checked;
              void act(() => transport.call({ method: "ext.set", params: { id: row.id, on } }));
            }}
          />
        </div>
      {/each}
    </div>
  {/if}
  {#if rows && rows.length === 0 && !picked}
    <p class="note" data-testid="ext-empty">
      An extension shows a kind of file its own way, formats or checks code, or gives agents tools. Add its folder, the one
      with its <code>ovra-extension.json</code>.
    </p>
  {/if}
  <p class="add">
    <button type="button" class="btn sm" onclick={() => void pick()} data-testid="ext-add-folder"
      >Add from folder…</button
    >
  </p>
{/if}
{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if browsing}
  <FolderBrowser {transport} opener={inspector} onclose={() => (browsing = false)} />
{/if}

<style>
  .title {
    color: var(--text);
  }
  .version {
    font-weight: 400;
    color: var(--text-2);
  }
  .sentences {
    margin: 0;
    padding-left: var(--sp-4);
  }
  code {
    font-size: 0.92em;
    overflow-wrap: anywhere;
  }
  .own {
    margin: 0;
    color: var(--text-2);
    font-style: italic;
  }
  .open {
    padding: 0;
    font: inherit;
    text-align: left;
    color: var(--text);
    background: none;
    border: 0;
    cursor: pointer;
  }
  .actions {
    display: flex;
    gap: var(--sp-2);
  }
  .add {
    margin: var(--sp-4) 0 0;
  }
  .link {
    padding: 0;
    font: inherit;
    color: var(--accent);
    background: none;
    border: 0;
    cursor: pointer;
  }
  .error {
    margin: var(--sp-2) 0 0;
    color: var(--danger);
  }
</style>
