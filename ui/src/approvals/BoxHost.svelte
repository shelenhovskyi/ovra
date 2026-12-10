<script lang="ts">
// Test-only host: each request ever asked as an approval box, kept after its answer as the board keeps it.
import type { Decision, PermissionRequest } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import ApprovalBox from "./ApprovalBox.svelte";
import type { Asked } from "./box";
import { approvalQueue } from "./queue.svelte";

let {
  transport,
  onanswer,
  page = false,
  one = false,
}: {
  transport: Transport;
  onanswer?: (decision: Decision, asked: Asked) => void;
  /** The first box is the open task's request, whose keys work from the page. */
  page?: boolean;
  /** One box that turns to each newer request, as a task's single box does. */
  one?: boolean;
} = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
// svelte-ignore state_referenced_locally
const queue = approvalQueue(transport);
let shown = $state<PermissionRequest[]>([]);
$effect(() => {
  const fresh = queue.pending.filter((r) => !shown.some((s) => s.id === r.id));
  if (fresh.length) shown = [...shown, ...fresh];
});
</script>

<input data-testid="field" aria-label="Elsewhere" />
<button type="button" data-testid="elsewhere">Elsewhere</button>
<div role="menu" data-testid="menu" tabindex="-1">Menu</div>
{#if one}
  {@const request = shown.at(-1)}
  {#if request}<ApprovalBox asked={{ kind: "tool", request }} where="demo" {onanswer} />{/if}
{:else}
{#each shown as request, i (request.id)}
  <ApprovalBox asked={{ kind: "tool", request }} where="demo" page={page && i === 0} {onanswer} />
{/each}
{/if}
