<script lang="ts">
// Test-only host: This week in its sheet, with the shell's context, opened as the project menu opens it.
import type { Transport } from "../lib/transport";
import SheetHost from "../sheet/SheetHost.svelte";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
const sheet = $derived(workspace.place.sheet);
</script>

{#if sheet?.kind === "view"}<SheetHost target={sheet} />{/if}
