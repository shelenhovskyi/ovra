<script lang="ts">
// Test-only host: the Needs you button with the shell's context and the live region.
import Announcer from "../kit/Announcer.svelte";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import NeedsButton from "./NeedsButton.svelte";

let { transport, workspace, onclosed }: { transport: Transport; workspace: Workspace; onclosed?: () => void } =
  $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

<Announcer />
<NeedsButton {onclosed} />
<button type="button" data-testid="behind">Behind</button>
