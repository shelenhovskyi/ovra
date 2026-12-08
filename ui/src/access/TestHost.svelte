<script lang="ts">
// Test-only host: a task's access chip, what it did without asking, with the shell's context.
import type { SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { provideOvra } from "../shell/context";
import type { Workspace } from "../shell/workspace.svelte";
import AccessChip from "./AccessChip.svelte";
import DidAlone from "./DidAlone.svelte";

let {
  transport,
  workspace,
  session,
  did,
  chipless,
}: {
  transport: Transport;
  workspace: Workspace;
  session?: SessionInfo;
  did?: SessionInfo;
  /** A task whose access opens from its More menu: no chip, a label and an open switch. */
  chipless?: SessionInfo;
} = $props();

let open = $state(false);
let label = $state("");

// svelte-ignore state_referenced_locally
provideOvra({ transport, workspace });
</script>

{#if session}<AccessChip {session} />{/if}
{#if chipless}
  <AccessChip session={chipless} look="differs" bind:open bind:label />
  <button type="button" data-testid="open-access" onclick={() => (open = true)}>{label}</button>
{/if}
{#if did}<DidAlone session={did} onlog={() => {}} />{/if}
