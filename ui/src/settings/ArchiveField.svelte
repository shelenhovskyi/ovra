<script lang="ts">
// Settings > Agents: when finished tasks leave the board for Earlier tasks
// on their own (ui/src/home/archive.ts). Archiving deletes nothing; Earlier
// tasks brings a task back.
import { ARCHIVE_AFTER_HOURS, agentPrefs, FINISHED_KEEP } from "../agents/prefs.svelte";

const AFTER: Record<number, string> = { 0: "Never", 1: "After an hour", 24: "After a day", 168: "After a week" };
const KEEP: Record<number, string> = { 0: "All of them", 10: "10", 20: "20", 50: "50" };
</script>

<div class="archive" data-testid="archive-rules">
  <label class="field">
    <span>Archive finished tasks</span>
    <select
      value={agentPrefs.archiveAfterHours}
      onchange={(e) => (agentPrefs.archiveAfterHours = Number(e.currentTarget.value))}
      aria-describedby="archive-why"
    >
      {#each ARCHIVE_AFTER_HOURS as hours (hours)}<option value={hours}>{AFTER[hours]}</option>{/each}
    </select>
  </label>
  <label class="field">
    <span>Finished tasks to keep on the board</span>
    <select
      value={agentPrefs.finishedKeep}
      onchange={(e) => (agentPrefs.finishedKeep = Number(e.currentTarget.value))}
      aria-describedby="archive-why"
    >
      {#each FINISHED_KEEP as count (count)}<option value={count}>{KEEP[count]}</option>{/each}
    </select>
  </label>
  <p class="hint" id="archive-why">Archived tasks stay in Earlier tasks, where you can open them again.</p>
</div>

<style>
  .archive {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-width: 480px;
  }
  .field {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
  }
  .hint {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
