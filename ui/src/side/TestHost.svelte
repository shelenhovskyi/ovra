<script lang="ts">
// Test-only host: the side with the context the shell provides, inside the element Half covers,
// beside the header's "Changes N" button.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Side from "./Side.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<div data-side-half>
  <button type="button" data-testid="centre-side">Changes</button>
  <Side />
</div>
