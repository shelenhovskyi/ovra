<script lang="ts">
// A task's short line: a command or a path in mono, so `ls` never reads as "Is".
import type { PhoneTask } from "./tasks";

let { task }: { task: PhoneTask } = $props();

// After the verb's space: a file named "it" must not match inside "Edit".
const at = $derived(task.code ? task.note.indexOf(` ${task.code}`) + 1 : 0);
</script>

{#if at > 0}{task.note.slice(0, at)}<code>{task.code}</code>{task.note.slice(at + task.code.length)}{:else}{task.note}{/if}

<style>
  code {
    font-family: var(--mono);
  }
</style>
