<script lang="ts">
// Settings > General on the board (docs/specs/redesign-board.md, G3): how
// Ovra looks, how it tells you a task needs you and whether the computer
// stays awake. The editor, keys, accessibility and the project's servers and
// copies are panes under it, listed below these fields.
import OutsideFields from "../outside/OutsideFields.svelte";
import KeepAwakeField from "../power/KeepAwakeField.svelte";
import NotifyFields from "./NotifyFields.svelte";
</script>

<section aria-labelledby="general-look" class="group">
  <h3 id="general-look">Look</h3>
  <div class="box">
    <p class="field"><span>Light or dark</span><strong>Follows your system</strong></p>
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
  .field strong {
    font-weight: 500;
  }
</style>
