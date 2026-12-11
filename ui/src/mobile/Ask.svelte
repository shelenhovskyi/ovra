<script lang="ts">
// One request in full, opened from Needs you: everything it would do, Deny
// and Allow, and the way to answer in words in its task. Once answered, the
// next request opens, and Needs you once none is left.
import ApprovalCard from "./ApprovalCard.svelte";
import Header from "./Header.svelte";
import Mark from "./Mark.svelte";
import { replaceWith } from "./nav";
import type { Phone } from "./phone.svelte";
import { href } from "./route";
import Screen from "./Screen.svelte";
import { phoneTasks } from "./tasks";

let { phone, request: id }: { phone: Phone; request: string } = $props();

const pending = $derived(phone.approvals.pending);
const at = $derived(pending.findIndex((r) => r.id === id));
const request = $derived(pending[at]);
const task = $derived(request ? phoneTasks(phone).find((t) => t.asking.some((r) => r.id === id)) : undefined);
const project = $derived(task?.project ? phone.project(task.project) : undefined);

$effect(() => {
  if (!phone.loaded || request) return;
  const [next] = pending;
  replaceWith(next ? href({ screen: "ask", request: next.id }) : href({ screen: "home" }));
});
</script>

{#snippet top()}
  <Header title="Permission" status={phone.status} retry={() => phone.retry()} back={href({ screen: "home" })}>
    {#snippet backLabel()}Needs you{/snippet}
    {#snippet sub()}
      {#if request}{at + 1} of {pending.length}{/if}
      {#if project}{" · "}<Mark projects={phone.projects} id={project.id} />{project.name}{/if}
    {/snippet}
  </Header>
{/snippet}

<Screen {top}>
  {#if request}
    <ApprovalCard {phone} {request} who={task?.title} />
    {#if task}
      <a class="words" href={href({ screen: "task", session: task.lead })}>Reply in words</a>
    {/if}
  {/if}
</Screen>

<style>
  .words {
    align-self: center;
    min-height: 44px;
    display: grid;
    place-items: center;
    color: var(--accent);
    text-decoration: none;
  }
</style>
