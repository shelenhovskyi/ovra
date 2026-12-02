<script lang="ts">
// Draws the open sheet by its kind (docs/specs/redesign-board.md, 2.3). Each
// kind's area renders its own `<Sheet>`: a task (track T), earlier tasks
// (H6); the small views are drawn here (S5). The project's Code stays
// mounted in the window instead (`BoardShell`). A kind whose area has not
// landed yet shows an empty sheet with its name.
import AuditLog from "../audit/AuditLog.svelte";
import Catalog from "../catalog/Catalog.svelte";
import Earlier from "../home/Earlier.svelte";
import ServersDock from "../servers/ServersDock.svelte";
import ServersPanel from "../servers/ServersPanel.svelte";
import { useOvra } from "../shell/context";
import type { SheetTarget } from "../shell/workspace.svelte";
import TaskSheet from "../task/TaskSheet.svelte";
import Sheet from "./Sheet.svelte";
import { provideInSheet, VIEW_SHEETS } from "./views";

let { target }: { target: Exclude<SheetTarget, { kind: "code" }> } = $props();

provideInSheet();
const { workspace } = useOvra();

const label = $derived(
  target.kind === "earlier" ? "Earlier tasks" : target.kind === "task" ? "Task" : VIEW_SHEETS[target.name].title,
);
</script>

{#if target.kind === "earlier" && workspace.project}
  <Earlier project={workspace.project.id} />
{:else if target.kind === "task"}
  <TaskSheet {target} />
{:else}
<Sheet {label}>
  {#snippet body()}
    {#if target.kind === "view"}
      {#if target.name === "audit"}<AuditLog />{:else if target.name === "catalog"}<Catalog />{:else}
        <!-- What runs, with its output, Restart and Stop, under the definitions that start it. -->
        <ServersPanel /><ServersDock />{/if}
    {/if}
  {/snippet}
</Sheet>
{/if}
