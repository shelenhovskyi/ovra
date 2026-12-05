<script lang="ts">
// Test-only host: one extension screen's place with the shell's context.
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import { Workspace } from "../shell/workspace.svelte";
import ExtScreen from "./ExtScreen.svelte";

let {
  transport,
  path,
  onchanged,
  onclosed,
}: { transport: Transport; path: string; onchanged: (text: string) => void; onclosed: () => void } = $props();

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
</script>

<ExtScreen project="p1" {path} ext="acme.csv-table" unsaved={() => "a,b"} {onchanged} {onclosed} />
