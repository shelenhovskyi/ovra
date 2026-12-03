<script lang="ts">
// The elements picked on a page and not sent yet, each with an optional note
// for the agent. The session's message box shows them as chips too. Below
// them, the ones sent, to check once the agent changed the page.
import { tick } from "svelte";
import type { PageInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { browserPicks, pickLabel } from "./picks.svelte";

/** `onEmptied` runs after the last pick is removed, to move focus on. */
let { page, onEmptied }: { page: PageInfo; onEmptied: () => void } = $props();

const picks = browserPicks(useOvra().transport);
const mine = $derived(picks.of(page.session).filter((p) => p.page === page.id));
const sent = $derived(picks.sent(page.session).filter((p) => p.page === page.id));
const removeButtons: Record<string, HTMLButtonElement> = $state({});

/** Removes a pick; focus goes to the next one's Remove, else the previous one's. */
async function remove(pickId: string): Promise<void> {
  const at = mine.findIndex((p) => p.pick.pick_id === pickId);
  const neighbour = mine[at + 1] ?? mine[at - 1];
  picks.remove(page.session, pickId);
  await tick();
  if (neighbour) removeButtons[neighbour.pick.pick_id]?.focus();
  else onEmptied();
}
</script>

{#if mine.length > 0}
  <ol class="picks" aria-label="Picked on this page">
    {#each mine as p (p.pick.pick_id)}
      <li data-testid="browser-pick-item">
        <span class="name">{pickLabel(p.pick)}</span>
        <input
          type="text"
          placeholder="Note for the agent (optional)"
          aria-label={`Note for ${pickLabel(p.pick)}`}
          value={p.pick.note ?? ""}
          oninput={(event) => picks.note(page.session, p.pick.pick_id, event.currentTarget.value)}
        />
        <button
          class="btn danger sm"
          type="button"
          aria-label={`Remove ${pickLabel(p.pick)}`}
          bind:this={removeButtons[p.pick.pick_id]}
          onclick={() => void remove(p.pick.pick_id)}>Remove</button
        >
      </li>
    {/each}
  </ol>
  <p class="hint">Picks go with your next message to this session.</p>
{/if}
{#if sent.length > 0}
  <ol class="picks" start={mine.length + 1} aria-label="Sent, to check">
    {#each sent as p (p.pick.pick_id)}
      <li data-testid="browser-sent-item">
        <span class="name">{pickLabel(p.pick)}</span>
        <span class="note">{p.pick.note}</span>
        <button
          class="btn quiet sm"
          type="button"
          aria-label={`Looks right: ${pickLabel(p.pick)}`}
          title="Looks right now"
          onclick={() => picks.fixed(page.session, p.pick.pick_id)}>✓</button
        >
        <button
          class="btn quiet sm"
          type="button"
          aria-label={`Not yet: ${pickLabel(p.pick)}`}
          title="Not yet: send it again with your next message"
          onclick={() => picks.again(page.session, p.pick.pick_id)}>↺</button
        >
      </li>
    {/each}
  </ol>
{/if}

<style>
  .picks {
    margin: 0;
    padding: 0 0 0 var(--sp-5);
  }
  .picks li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    padding: 2px 0;
  }
  .name {
    min-width: 0;
    max-width: 40%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text-2);
  }
  .hint {
    margin: 0;
    color: var(--text-2);
    font-size: var(--fs-ui);
  }
  input {
    flex: 1;
    min-width: 0;
    font: inherit;
    color: inherit;
    padding: var(--sp-1) var(--sp-3);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
</style>
