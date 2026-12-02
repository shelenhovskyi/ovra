<script lang="ts">
// Test-only host: the app glue and the Settings fields with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import Outside from "./Outside.svelte";
import OutsideFields from "./OutsideFields.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Outside />
<OutsideFields />
