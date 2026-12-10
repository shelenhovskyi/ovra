<script lang="ts">
// Test-only host: one screen frame with the shell's context, read from the
// store as the conversation reads it.
import type { Screen } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import ScreenFrame from "./ScreenFrame.svelte";
import { screens } from "./screens.svelte";

let { transport, screen, draft }: { transport: Transport; screen: Screen; draft: (text: string) => boolean } = $props();
// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
// svelte-ignore state_referenced_locally
const all = screens(transport);
const found = $derived(all.of(screen.session, screen.tool_use_id));
</script>

{#if found}<ScreenFrame screen={found} {draft} />{/if}
