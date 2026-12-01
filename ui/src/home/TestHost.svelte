<script lang="ts">
// Test-only host: the board in a grid like the shell's, or Earlier tasks, with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Board from "./Board.svelte";
import Earlier from "./Earlier.svelte";

let {
  transport,
  workspace,
  view = "board",
}: { transport: Transport; workspace: Workspace; view?: "board" | "earlier" } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

{#if view === "earlier"}<Earlier project="p1" />{:else}<div class="board-host"><Board /></div>{/if}
