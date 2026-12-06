<script lang="ts">
// The top of a card on Needs you: what kind of card, whose project, and the
// task it belongs to, which opens it.
import Mark from "./Mark.svelte";
import type { Phone } from "./phone.svelte";
import { href } from "./route";
import type { PhoneTask } from "./tasks";

let {
  phone,
  task,
  kind,
  tone = "waits",
}: { phone: Phone; task: PhoneTask; kind: string; tone?: "waits" | "ready" | "failed" } = $props();
const project = $derived(task.project ? phone.project(task.project) : undefined);
</script>

<p class="head">
  <span class="kind {tone}">{kind}</span>
  {#if project && phone.projects.length > 1}<span class="where"
      ><Mark projects={phone.projects} id={project.id} />{project.name}</span
    >{/if}
</p>
<a class="task" href={href({ screen: "task", session: task.lead })}>{task.title}</a>

<style>
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: var(--sp-2);
    margin: 0;
    font: 600 0.8125rem / 1.125rem var(--font);
  }
  .waits {
    color: var(--waits);
  }
  .ready {
    color: var(--ok);
  }
  .failed {
    color: var(--danger);
  }
  .where {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    min-width: 0;
    color: var(--text-2);
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .task {
    margin-top: calc(-1 * var(--sp-2));
    font: 400 0.8125rem / 1.125rem var(--font);
    color: var(--text-2);
    text-decoration: none;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
