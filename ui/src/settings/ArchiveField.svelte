<script lang="ts">
// Settings > Agents: when finished tasks leave the list for Earlier tasks
// on their own (ui/src/home/archive.ts). Archiving deletes nothing; Earlier
// tasks brings a task back.
import { ARCHIVE_AFTER_HOURS, agentPrefs, FINISHED_KEEP } from "../agents/prefs.svelte";

const AFTER: Record<number, string> = { 0: "Never", 1: "After an hour", 24: "After a day", 168: "After a week" };
const KEEP: Record<number, string> = { 0: "All of them", 10: "10", 20: "20", 50: "50" };
</script>

<div class="archive" data-testid="archive-rules">
  <div class="xrow">
    <span class="text">
      <label for="archive-after">Archive finished tasks</label>
      <span class="hint" id="archive-why">They stay in Earlier tasks, where you can open them again.</span>
    </span>
    <select
      id="archive-after"
      value={agentPrefs.archiveAfterHours}
      onchange={(e) => (agentPrefs.archiveAfterHours = Number(e.currentTarget.value))}
      aria-describedby="archive-why"
    >
      {#each ARCHIVE_AFTER_HOURS as hours (hours)}<option value={hours}>{AFTER[hours]}</option>{/each}
    </select>
  </div>
  <div class="xrow">
    <span class="text"><label for="archive-keep">Finished tasks to keep in the list</label></span>
    <select
      id="archive-keep"
      aria-describedby="archive-why"
      value={agentPrefs.finishedKeep}
      onchange={(e) => (agentPrefs.finishedKeep = Number(e.currentTarget.value))}
    >
      {#each FINISHED_KEEP as count (count)}<option value={count}>{KEEP[count]}</option>{/each}
    </select>
  </div>
</div>

<style>
  /* Two rows in one island row: the same hairline between them. */
  .xrow {
    min-height: calc(44px - 2 * var(--sp-2));
  }
  .xrow + .xrow {
    margin-top: var(--sp-2);
    padding-top: var(--sp-2);
    border-top: 1px solid var(--separator);
  }
</style>
