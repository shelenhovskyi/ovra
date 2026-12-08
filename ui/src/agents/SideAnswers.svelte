<script lang="ts">
// Side questions of one task and their answers (`docs/specs/side-questions.md`),
// above the reply box. The session never sees them; Close forgets one.

import Pulse from "../kit/Pulse.svelte";
import { scrollEnd } from "../kit/scroll-end";
import type { SessionId } from "../lib/protocol";
import AgentText from "./AgentText.svelte";
import type { Asides } from "./asides.svelte";

let { asides, session, onlink }: { asides: Asides; session: SessionId; onlink?: (href: string) => void } = $props();

const list = $derived(asides.of(session));
</script>

{#if list.length > 0}
  <section class="asides" aria-label="Side questions" data-testid="side-answers" {@attach scrollEnd}>
    {#each list as aside (aside.id)}
      <article class="aside" data-testid="side-answer" aria-busy={aside.answer === null && aside.error === null}>
        <div class="head">
          <span class="question" title={aside.question}>{aside.question}</span>
          <button type="button" class="btn sm" aria-label={`Close "${aside.question}"`} onclick={() => asides.close(session, aside.id)}
            >Close</button
          >
        </div>
        {#if aside.error !== null}
          <p class="error" role="alert">{aside.error}</p>
        {:else if aside.answer === null}
          <p class="wait" role="status"><Pulse word="Answering, the task goes on" /></p>
        {:else}
          <div class="answer"><AgentText text={aside.answer} {onlink} /></div>
        {/if}
      </article>
    {/each}
  </section>
{/if}

<style>
  .asides {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-height: 40vh;
    padding: var(--sp-2) var(--sp-3) calc(var(--sp-2) + var(--end-room, 0px));
    overflow-y: auto;
    border-top: 1px solid var(--border);
  }
  .aside {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
  }
  .question {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .wait,
  .error {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    color: var(--danger);
  }
</style>
