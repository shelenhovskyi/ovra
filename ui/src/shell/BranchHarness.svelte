<script lang="ts">
// Test-only: the top bar's branch button with a fake core.
import BranchButton from "./BranchButton.svelte";
import { type Ovra, provideOvra } from "./context";

let { ovra }: { ovra: Ovra } = $props();
// svelte-ignore state_referenced_locally
provideOvra(ovra);
// svelte-ignore state_referenced_locally
const { workspace } = ovra;
</script>

{#if workspace.project}<BranchButton project={workspace.project} />{/if}
