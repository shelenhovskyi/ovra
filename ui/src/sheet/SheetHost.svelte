<script lang="ts">
// Draws the sheet the centre shows (docs/specs/redesign-board.md, 2.3):
// earlier tasks (their area renders its own `<Sheet>`) or one of the small
// views, drawn here. A task and the project's Code are not sheets in the
// list window: it opens them in the centre and the side (`ListShell`).
import AuditLog from "../audit/AuditLog.svelte";
import Catalog from "../catalog/Catalog.svelte";
import Earlier from "../home/Earlier.svelte";
import ServersDock from "../servers/ServersDock.svelte";
import ServersPanel from "../servers/ServersPanel.svelte";
import { useOvra } from "../shell/context";
import type { SheetTarget } from "../shell/workspace.svelte";
import Week from "../stats/Week.svelte";
import Sheet from "./Sheet.svelte";
import { provideInSheet, VIEW_SHEETS } from "./views";

let { target }: { target: Extract<SheetTarget, { kind: "earlier" | "view" }> } = $props();

provideInSheet();
const { workspace } = useOvra();

const label = $derived(target.kind === "earlier" ? "Earlier tasks" : VIEW_SHEETS[target.name].title);
</script>

{#if target.kind === "earlier" && workspace.project}
  <Earlier project={workspace.project.id} />
{:else}
<Sheet {label}>
  {#snippet body()}
    {#if target.kind === "view"}
      {#if target.name === "audit"}<AuditLog />{:else if target.name === "catalog"}<Catalog />{:else if target.name === "week"}<Week />{:else}
        <!-- What runs, with its output, Restart and Stop, under the definitions that start it. -->
        <ServersPanel /><ServersDock />{/if}
    {/if}
  {/snippet}
</Sheet>
{/if}
