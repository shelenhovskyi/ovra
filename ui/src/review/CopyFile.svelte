<script lang="ts">
// A changed image or new table of a task, drawn from the task's copy, read
// only (`review.file`; `copy-file.ts` says which files).
import type { ReviewId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import ImageView from "../viewers/ImageView.svelte";
import { viewFor } from "../viewers/kind";
import { parseTable, type Shape, type Table } from "./copy-file";

let {
  transport,
  id,
  path,
  shape,
  version = 0,
}: {
  transport: Transport;
  id: ReviewId;
  path: string;
  shape: Shape;
  /** Bumped when the item's files change: the file is read again. */
  version?: number;
} = $props();

type Shown = { image: string } | { table: Table } | { note: string };
let shown = $state<Shown | null>(null);

$effect(() => {
  const [item, file, kind] = [id, path, shape];
  void version;
  let live = true;
  transport
    .call({ method: "review.file", params: { id: item, path: file } })
    .then(({ data }) => {
      if (!live) return;
      const view = viewFor(data.path, data.body);
      if (view.kind === "too_large") shown = { note: `${file} is too large to show here.` };
      else if (kind === "image" && view.kind === "image") shown = { image: view.src };
      else if (kind === "table" && view.kind === "text") shown = { table: parseTable(view.text, file) };
      else shown = { note: `${file} cannot be shown here.` };
    })
    .catch((err: unknown) => {
      if (!live) return;
      const why = err instanceof CoreError ? err.error.message : String(err);
      shown = { note: `Could not read ${file}: ${why}` };
    });
  return () => {
    live = false;
  };
});
</script>

<div class="copy-file" data-testid="copy-file">
  {#if !shown}
    <p class="note">Loading {path}…</p>
  {:else if "image" in shown}
    <ImageView src={shown.image} {path} />
  {:else if "table" in shown}
    {@const table = shown.table}
    <div class="scroll" tabindex="-1">
      <table>
        <thead>
          <tr>{#each table.head as cell, n (n)}<th scope="col">{cell}</th>{/each}</tr>
        </thead>
        <tbody>
          {#each table.rows as row, r (r)}
            <tr>{#each row as cell, n (n)}<td>{cell}</td>{/each}</tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if table.more > 0}<p class="note">{table.more === 1 ? "1 more row" : `${table.more} more rows`}</p>{/if}
  {:else}
    <p class="note">{shown.note}</p>
  {/if}
</div>

<style>
  .copy-file {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-width: 0;
  }
  .scroll {
    overflow: auto;
    max-height: 60vh;
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
  }
  table {
    border-collapse: collapse;
    font-family: var(--mono);
    font-size: var(--fs-ui);
  }
  th,
  td {
    padding: var(--sp-1) var(--sp-2);
    text-align: left;
    white-space: nowrap;
    border-bottom: 1px solid var(--separator);
  }
  th {
    position: sticky;
    top: 0;
    font-weight: 600;
    background: var(--s2);
  }
  .note {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
</style>
