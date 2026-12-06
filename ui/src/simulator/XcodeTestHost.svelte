<script lang="ts">
// Test-only host: the Xcode tools field with the context the shell provides.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import XcodeToolsField from "./XcodeToolsField.svelte";

let { transport, workspace }: { transport: Transport; workspace: Workspace } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<XcodeToolsField />
