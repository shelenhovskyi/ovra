<script lang="ts">
// Test-only host: the Coordinator page and the `Mod+N` box with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import OverPage from "./OverPage.svelte";
import Page from "./Page.svelte";
import QuickBox from "./QuickBox.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

{#if workspace.selected === "coordinator" && workspace.over}<OverPage
    over={workspace.over.key}
    name={workspace.over.name}
  />{:else if workspace.selected === "coordinator"}<Page />{/if}
<QuickBox />
