<script lang="ts">
// Renaming a project or a group in place (docs/specs/project-groups.md):
// Enter or leaving the field keeps the name, Escape drops it.
let {
  value,
  label,
  onsave,
}: {
  value: string;
  /** What is being renamed, read out: "Name of spark". */
  label: string;
  /** The new name, or null when the person dropped it or kept it as it was. */
  onsave: (name: string | null) => void;
} = $props();

let done = false;

function finish(name: string | null): void {
  if (done) return;
  done = true;
  const kept = name?.trim();
  onsave(kept && kept !== value ? kept : null);
}

function focus(node: HTMLInputElement): void {
  node.focus();
  node.select();
}
</script>

<input
  class="name-field"
  aria-label={label}
  {value}
  use:focus
  onclick={(e) => e.stopPropagation()}
  ondblclick={(e) => e.stopPropagation()}
  onkeydown={(e) => {
    e.stopPropagation();
    if (e.code === "Enter" || e.code === "NumpadEnter") {
      e.preventDefault();
      finish(e.currentTarget.value);
    } else if (e.code === "Escape") {
      e.preventDefault();
      finish(null);
    }
  }}
  onblur={(e) => finish(e.currentTarget.value)}
/>

<style>
  .name-field {
    width: 100%;
    min-width: 0;
    padding: 0 var(--sp-1);
    color: var(--text);
    font: inherit;
    background: var(--s1);
    border: 1px solid var(--accent);
    border-radius: var(--r-sm);
    outline: none;
  }
</style>
