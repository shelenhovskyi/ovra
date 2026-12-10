<script lang="ts">
// Settings > About: everything Ovra keeps in one file, and that file
// brought in on another computer (docs/specs/export-import.md). An import
// asks once, since it cannot be undone, and afterwards offers Locate… for
// projects whose folder is elsewhere here.
import ResultLine from "../kit/ResultLine.svelte";
import type { Imported, Project } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { applyUi, keepResult, readUi, takeResult } from "./export-import";

let { transport }: { transport: Transport } = $props();

// What an import said before the window reloaded to apply its preferences.
const kept = takeResult();
let said = $state(kept?.said ?? "");
/** The kept file to import and the name the person knows it by, while asking. */
let asking = $state<{ name: string; file: string } | null>(null);
let missing = $state<Project[]>(kept?.missing ?? []);
let busy = $state(false);
let input = $state<HTMLInputElement>();

function failed(err: unknown): void {
  const message = err instanceof Error ? err.message : (err as { message?: string })?.message;
  said = message ?? String(err);
}

async function exportAll(): Promise<void> {
  busy = true;
  said = "";
  try {
    const { name } = (await transport.call({ method: "info.export", params: { ui: readUi(localStorage) } })).data;
    const away = "Keys, task copies and project files are not in it.";
    if (transport.saveExport) {
      const path = await transport.saveExport(name);
      if (path) said = `Saved to ${path}. ${away}`;
    } else {
      await transport.call({ method: "info.show_exports" });
      said = `Saved as ${name} in the exports folder. ${away}`;
    }
  } catch (err) {
    failed(err);
  } finally {
    busy = false;
  }
}

async function pick(): Promise<void> {
  said = "";
  try {
    if (transport.pickImport) {
      asking = await transport.pickImport();
    } else {
      input?.click();
    }
  } catch (err) {
    failed(err);
  }
}

async function received(event: Event): Promise<void> {
  const file = (event.currentTarget as HTMLInputElement).files?.[0];
  if (!file) return;
  try {
    const data = await base64(file);
    const { name } = (await transport.call({ method: "info.receive_import", params: { data } })).data;
    asking = { name, file: file.name };
  } catch (err) {
    failed(err);
  }
}

async function base64(file: Blob): Promise<string> {
  const url = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error);
    reader.readAsDataURL(file);
  });
  return url.slice(url.indexOf(",") + 1);
}

async function importNow(name: string): Promise<void> {
  asking = null;
  busy = true;
  try {
    const done: Imported = (await transport.call({ method: "info.import", params: { name } })).data;
    const count = done.added.length;
    said =
      count === 0
        ? "Nothing new: all of it is here already."
        : `Added ${count} ${count === 1 ? "project" : "projects"} with their settings.`;
    missing = done.added.filter((p) => done.missing.includes(p.id));
    if (applyUi(localStorage, done.ui) > 0) {
      // The window reads its preferences when it loads.
      keepResult({ said, missing });
      location.reload();
    }
  } catch (err) {
    failed(err);
  } finally {
    busy = false;
  }
}

async function locate(project: Project): Promise<void> {
  try {
    const root = await transport.pickFolder?.();
    if (!root) return;
    await transport.call({ method: "projects.relocate", params: { id: project.id, root } });
    missing = missing.filter((p) => p.id !== project.id);
  } catch (err) {
    failed(err);
  }
}
</script>

<p class="field" data-testid="about-export">
  <span>All data</span>
  <span class="buttons">
    <button type="button" class="btn sm" disabled={busy} onclick={() => void exportAll()}>Export all…</button>
    <button type="button" class="btn sm" disabled={busy} onclick={() => void pick()}>Import…</button>
  </span>
  {#if !transport.pickImport}
    <input bind:this={input} type="file" accept=".ovra" hidden onchange={(e) => void received(e)} />
  {/if}
</p>
{#if asking}
  {@const name = asking.name}
  <p class="field" data-testid="import-ask">
    <span>Import {asking.file}? It adds what this Ovra lacks and cannot be undone.</span>
    <span class="buttons">
      <button type="button" class="btn sm primary" onclick={() => void importNow(name)}>Import</button>
      <button type="button" class="btn sm" onclick={() => (asking = null)}>Cancel</button>
    </span>
  </p>
{/if}
{#if said}<ResultLine text={said} />{/if}
{#each missing as project (project.id)}
  <p class="field" data-testid="import-missing">
    <span>{project.name}: folder not found</span>
    {#if transport.pickFolder}
      <button type="button" class="btn sm" onclick={() => void locate(project)}>Locate…</button>
    {/if}
  </p>
{/each}

<style>
  .buttons {
    display: flex;
    gap: var(--btn-gap);
  }
</style>
