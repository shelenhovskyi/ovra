<script lang="ts">
// Test-only host: the side with the context the shell provides, inside the element Full covers,
// beside the header's "Changes N" button.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Data from "./Data.svelte";
import Side from "./Side.svelte";

let { transport, workspace, data = false }: { transport: Transport; workspace: Workspace; data?: boolean } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<div data-side-full>
  <button type="button" data-testid="centre-side">Changes</button>
  {#if data}<Data project="p1" session={null} />{:else}<Side />{/if}
</div>
