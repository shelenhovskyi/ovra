<script lang="ts">
// Settings > General > Copies: what the project's task copies take on disk,
// and Clean up, which ends the tasks whose agents all stopped so their copies
// go. A copy whose work waits for the person stays.
import { diskLabel } from "../agents/resources";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { Copies, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

const { transport, project }: { transport: Transport; project: ProjectId } = $props();

let copies = $state<Copies | null>(null);
let busy = $state(false);
/** Clean up ran: what it left is work that waits for the person. */
let cleaned = $state(false);

$effect(() => {
  copies = null;
  const asked = project;
  transport
    .call({ method: "orchestration.copies", params: { project: asked } })
    .then(({ data }) => {
      if (asked === project) copies = data;
    })
    // A front end without tasks has no copies.
    .catch(() => undefined);
});

async function cleanUp(): Promise<void> {
  busy = true;
  try {
    const { data } = await transport.call({ method: "orchestration.clean_up", params: { project } });
    copies = data;
    cleaned = true;
  } catch {
    // The line shows what the core last said.
  } finally {
    busy = false;
  }
}
</script>

{#if copies?.disk && copies.disk.bytes > 0}
  <div class="xrow" data-testid="copies-disk">
    <span class="text">Task copies use {diskLabel(copies.disk)}</span>
    {#if copies.stopped > 0 && cleaned}
      <span class="hint" data-testid="copies-waiting"
        >{copies.stopped === 1 ? "1 stopped task keeps its copy" : `${copies.stopped} stopped tasks keep their copies`} until
        you keep or discard the work.</span
      >
    {:else if copies.stopped > 0}
      <button
        type="button"
        class="btn sm"
        disabled={busy}
        aria-busy={busy}
        title="Removes the copies of stopped tasks and their build output. A copy whose work waits for you stays."
        onclick={() => void cleanUp()}
        >{#if busy}<StatusGlyph kind="working" />Cleaning up…{:else}Clean up{/if}</button
      >
    {/if}
  </div>
{/if}
