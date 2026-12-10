<script lang="ts">
// Test-only host: the top bar's update button and Settings > About's
// Updates field, with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import UpdateButton from "./UpdateButton.svelte";
import UpdatesField from "./UpdatesField.svelte";

let { transport }: { transport: Transport } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: {} as Workspace });
</script>

<UpdateButton />
<UpdatesField />
