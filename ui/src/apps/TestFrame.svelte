<script lang="ts">
// Test-only host: one screen frame with the shell's context.
import type { Screen } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import ScreenFrame from "./ScreenFrame.svelte";

let { transport, screen, draft }: { transport: Transport; screen: Screen; draft: (text: string) => boolean } = $props();
// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
</script>

<ScreenFrame {screen} {draft} />
