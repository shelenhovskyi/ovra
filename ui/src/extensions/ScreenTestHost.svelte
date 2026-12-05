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
  clean = false,
}: {
  transport: Transport;
  path: string;
  onchanged: (text: string) => void;
  onclosed: () => void;
  /** The file has no unsaved edits: the screen reads it from disk. */
  clean?: boolean;
} = $props();

let disk = $state<string | null>("a,b");
/** The file changes on disk. */
export function write(text: string): void {
  disk = text;
}

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace: new Workspace() });
</script>

<ExtScreen project="p1" {path} ext="acme.csv-table" unsaved={() => (clean ? null : "a,b")} {disk} {onchanged} {onclosed} />
