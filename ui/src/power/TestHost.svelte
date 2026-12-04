<script lang="ts">
// Test-only host: the keep-awake field with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import KeepAwakeField from "./KeepAwakeField.svelte";

let { transport }: { transport: Transport } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
</script>

<KeepAwakeField />
