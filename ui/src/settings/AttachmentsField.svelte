<script lang="ts">
// Settings > General > Copies: what the files pasted or dropped into the
// project's message boxes take in Ovra's data folder, and Clean up, which
// removes those no message used today (docs/specs/attachments.md).
import { bytes } from "../agents/resources";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import type { AttachmentUsage, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

const { transport, project }: { transport: Transport; project: ProjectId } = $props();

let usage = $state<AttachmentUsage | null>(null);
let busy = $state(false);

$effect(() => {
  usage = null;
  const asked = project;
  transport
    .call({ method: "context.usage", params: { project: asked } })
    .then(({ data }) => {
      if (asked === project) usage = data;
    })
    // A front end that keeps no attachments shows no line.
    .catch(() => undefined);
});

async function cleanUp(): Promise<void> {
  busy = true;
  try {
    const { data } = await transport.call({ method: "context.clean_up", params: { project } });
    usage = data;
  } catch {
    // The line shows what the core last said.
  } finally {
    busy = false;
  }
}
</script>

{#if usage && usage.bytes > 0}
  <div class="xrow" data-testid="attachments-disk">
    <span class="text">Attachments use {bytes(usage.bytes)}</span>
    {#if usage.removable > 0}
      <button
        type="button"
        class="btn sm"
        disabled={busy}
        aria-busy={busy}
        title="Removes the files pasted or dropped into messages that no message used today. Ovra also removes one unused for 30 days."
        onclick={() => void cleanUp()}
        >{#if busy}<StatusGlyph kind="working" />Cleaning up…{:else}Clean up{/if}</button
      >
    {/if}
  </div>
{/if}
