<script lang="ts">
// One editor group of the main area (docs/specs/split-editor.md): its tab
// strip or its file. Panels inside see the workspace as this group's
// (`groupView`). Focus or a click inside focuses the group, and a tab
// dragged from the other group can be dropped here (`tabDrops`).

import { engine, loadEngine } from "../editor/load-engine";
import { dragging, moveTab, tabDrops } from "../editor/open-files.svelte";
import Tabs from "../editor/Tabs.svelte";
import Viewer from "../viewers/Viewer.svelte";
import { provideOvra, useOvra } from "./context";
import { type GroupIndex, groupView } from "./workspace.svelte";

let { group, part }: { group: GroupIndex; part: "tabs" | "file" } = $props();

const { transport, workspace } = useOvra();
// svelte-ignore state_referenced_locally
const own = groupView(workspace, group);
provideOvra({ transport, workspace: own });

/** A tab from the other group is dragged over this one (the strip it came from follows the drag). */
const over = $derived(dragging.over === group);

$effect(() => {
  tabDrops.set(group, (path) => moveTab(workspace, path, group));
  return () => tabDrops.delete(group);
});

function focus(): void {
  workspace.focusGroup(group);
}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="group {part}"
  class:over
  data-group={group}
  data-focused={own.focused || undefined}
  onfocusin={focus}
  onpointerdown={focus}
>
  {#if part === "tabs"}
    <Tabs {group} />
  {:else if own.mode === "edit"}
    <!-- At once when the editor's CodeMirror part has loaded (load-engine.ts), as it has once a project is open. -->
    {#await engine() ?? loadEngine() then { Editor }}<Editor />{/await}
  {:else}
    <Viewer />
  {/if}
</div>

<style>
  .group {
    min-width: 0;
    min-height: 0;
  }
  .file {
    height: 100%;
  }
  .over {
    outline: 2px dashed var(--accent);
    outline-offset: -2px;
  }
</style>
