<script lang="ts" module>
export type Notice = {
  text: string;
  /** Opens the task it names. */
  open?: () => void;
  /** Takes back what it says happened. */
  undo?: () => void | Promise<void>;
};
</script>

<script lang="ts">
// One line over the Coordinator field: the task just started, a task just
// archived, or what changed while the person was away. It stays until
// dismissed (nothing times out and shifts the rows) and never takes the
// focus: after Start the focus stays in the empty field.

let { notice, ondismiss }: { notice: Notice; ondismiss: () => void } = $props();
</script>

<div class="notice" role="status">
  <p>{notice.text}</p>
  <div class="actions">
    {#if notice.open}<button type="button" class="btn sm" onclick={notice.open}>Open</button>{/if}
    {#if notice.undo}<button type="button" class="btn sm" onclick={notice.undo}>Undo</button>{/if}
    <span class="grow"></span>
    <button type="button" class="btn quiet sm" onclick={ondismiss}>Dismiss</button>
  </div>
</div>

<style>
  .notice {
    display: flex;
    flex-direction: column;
    gap: var(--gap-ctl);
    margin-bottom: var(--sp-2);
    padding: var(--sp-3);
    background: var(--s3);
    border-radius: var(--r-lg);
  }
  p {
    margin: 0;
    font: var(--t-small);
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
  }
  .grow {
    flex: 1;
  }
</style>
