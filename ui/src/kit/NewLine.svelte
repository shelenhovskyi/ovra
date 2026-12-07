<script lang="ts">
// The line above the first reply the person has not seen yet, in a task's or
// the Coordinator's conversation: drawn when it opens, gone when it closes.
</script>

<li class="new-line" data-testid="new-divider" data-copy-skip data-find-skip><span>New</span></li>

<style>
  .new-line {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    color: var(--accent);
    font: var(--t-caption);
    list-style: none;
    user-select: none;
  }
  .new-line::before {
    content: "";
    flex: 1;
    height: 1px;
    background: color-mix(in srgb, var(--accent) 50%, transparent);
  }
</style>
