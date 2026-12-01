<script lang="ts">
// Shown while the core polls folders because the OS ran out of file
// watches (`fs.watch_limited`). Dismissing hides it until the count grows.
let { unwatched }: { unwatched: number } = $props();

const SETTING = "fs.inotify.max_user_watches=524288";
let dismissed = $state<number | null>(null);
</script>

{#if unwatched > (dismissed ?? 0)}
  <div class="notice" role="status" data-testid="watch-limit-notice">
    <p>{unwatched === 1 ? "1 folder is" : `${unwatched} folders are`} not watched; changes show up late.</p>
    <details>
      <summary>Details</summary>
      <p>
        The system limit on file watches is reached, so Ovra checks these folders every few seconds. On Linux, run
        <code>sudo sysctl {SETTING}</code>; to keep it, add <code>{SETTING}</code> to
        <code>/etc/sysctl.d/99-inotify.conf</code>.
      </p>
    </details>
    <button class="btn quiet sm" type="button" onclick={() => (dismissed = unwatched)}>Dismiss</button>
  </div>
{/if}

<style>
  .notice {
    margin: 0 var(--sp-2) var(--sp-2);
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--radius);
    background: var(--warn-soft);
    color: var(--text);
    font-size: var(--fs-ui);
  }
  p {
    margin: 0 0 var(--sp-2);
  }
  summary {
    color: var(--text-2);
    cursor: pointer;
  }
  details p {
    margin-top: var(--sp-1);
    color: var(--text-2);
  }
  code {
    user-select: all;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  button {
    margin-top: var(--sp-1);
  }
</style>
