<script lang="ts">
// Settings > General on the board (docs/specs/redesign-board.md, G3): how
// Ovra looks, how it tells you a task needs you and whether the computer
// stays awake. The editor, keys, accessibility and the project's servers and
// copies are panes under it, listed below these fields.
import { agentPrefs } from "../agents/prefs.svelte";
import LookFields from "../look/LookFields.svelte";
import OutsideFields from "../outside/OutsideFields.svelte";
import KeepAwakeField from "../power/KeepAwakeField.svelte";
import { useOvra } from "../shell/context";
import { windowZoom, ZOOM_STEPS, zoomLabel } from "../shell/zoom.svelte";
import NotifyFields from "./NotifyFields.svelte";
import { settings } from "./panes.svelte";

const { transport } = useOvra();
</script>

<section aria-labelledby="general-look" class="group">
  <h3 id="general-look">Look</h3>
  <div class="box">
    <LookFields onedit={() => (settings.pane = "themes")} />
    <!-- The app zooms its window; a browser tab has its own zoom (Ctrl+=). -->
    {#if transport.setZoom}
      <label class="field">
        <span>Window size</span>
        <select
          value={windowZoom.level}
          onchange={(e) => (windowZoom.level = Number(e.currentTarget.value))}
          data-testid="window-zoom"
        >
          {#each ZOOM_STEPS as level (level)}
            <option value={level}>{zoomLabel(level)}</option>
          {/each}
        </select>
      </label>
    {/if}
    <!-- Where a task's agents open, for every task (round 13, 7A); an agent row's menu opens one elsewhere once. -->
    <label class="field">
      <span>A task's agents open</span>
      <select
        value={agentPrefs.agentsOpen}
        onchange={(e) => (agentPrefs.agentsOpen = e.currentTarget.value === "middle" ? "middle" : "beside")}
        data-testid="agents-open"
      >
        <option value="beside">Beside the task</option>
        <option value="middle">In the middle</option>
      </select>
    </label>
  </div>
</section>
<section aria-labelledby="general-notify" class="group">
  <h3 id="general-notify">Notifications and power</h3>
  <div class="box">
    <NotifyFields />
    <OutsideFields />
    <KeepAwakeField />
  </div>
</section>

<style>
  .group + .group {
    margin-top: var(--sp-5);
  }
  .group:last-child {
    margin-bottom: var(--sp-4);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .field {
    display: flex;
    gap: var(--sp-3);
    margin: 0;
  }
  .field span {
    min-width: 160px;
    color: var(--text-2);
  }
  label.field {
    align-items: center;
    margin-top: var(--sp-3);
  }
  select {
    box-sizing: border-box;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
</style>
