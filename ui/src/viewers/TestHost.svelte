<script lang="ts">
// Test-only host: gives Viewer the context the shell normally provides.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import QuickLook from "./QuickLook.svelte";
import Viewer from "./Viewer.svelte";

let {
  transport,
  workspace,
  quick = false,
}: { transport: Transport; workspace: Workspace /** Quick Look instead of the viewer. */; quick?: boolean } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

{#if quick}<QuickLook />{:else}<Viewer />{/if}
