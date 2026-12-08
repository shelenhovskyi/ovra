<script lang="ts">
// How full a Claude task's context is, as a small ring by its model word
// (Settings > Extras > Context meter, off by default). The number shows
// only from 70%, where the ring turns amber. Pressing it asks the agent what
// fills the context, by part, and offers Compact now.

import { agentPrefs } from "../agents/prefs.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import { scrollEnd } from "../kit/scroll-end";
import type { ContextBreakdown, SessionInfo } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { CONTEXT_WARN, contextPercent } from "./usage";
import { contextLine, tokens } from "./words";

let { session, up = false }: { session: SessionInfo; up?: boolean } = $props();

const { transport } = useOvra();
const sessions = agentSessions(transport);

let open = $state(false);
let parts = $state<ContextBreakdown | null>(null);
let error = $state<string | null>(null);

const percent = $derived(agentPrefs.contextMeter ? contextPercent(session.usage) : null);
const warn = $derived(percent !== null && percent >= CONTEXT_WARN);
const idle = $derived(session.status.state === "idle");
/** The ring's arc: a circle of radius 6 is 37.7 long. */
const arc = $derived(((percent ?? 0) / 100) * 37.7);

function text(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  return err instanceof Error ? err.message : String(err);
}

async function toggle(): Promise<void> {
  open = !open;
  if (!open) return;
  parts = null;
  try {
    parts = (await transport.call({ method: "agents.context", params: { session: session.id } })).data;
  } catch {
    // An older claude, or a task that ended: the total says enough.
    parts = null;
  }
}

/** Claude summarizes the conversation now, as `/compact` typed in the reply box does. */
async function compact(): Promise<void> {
  try {
    await sessions.send(session.id, "/compact");
    error = null;
    open = false;
  } catch (err) {
    error = text(err);
  }
}
</script>

{#if percent !== null}
  <span class="ring-at">
    <button
      type="button"
      class="btn quiet sm ring"
      class:warn
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-label={`Context ${percent}% full`}
      title={`Context ${percent}% full`}
      data-testid="context-ring"
      onclick={() => void toggle()}
      ><svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"
        ><circle class="track" cx="8" cy="8" r="6" /><circle
          class="fill"
          cx="8"
          cy="8"
          r="6"
          stroke-dasharray={`${arc} 37.7`}
        /></svg
      >{#if warn}<span>{percent}%</span>{/if}</button
    >
    {#if open}
      <div class="place" class:up {@attach inside} {@attach scrollEnd}>
        <Popover label="Context" onclose={() => (open = false)}>
          <div class="menu" data-testid="context-menu">
            <p class="total">{contextLine(session.usage) ?? ""}</p>
            {#if parts}
              <ul aria-label="What fills it">
                {#each parts.parts as part (part.name)}
                  <li class:room={part.kind !== "used"}>
                    <span class="name">{part.name}</span><span class="tokens">{tokens(part.tokens)}</span>
                  </li>
                {/each}
              </ul>
            {/if}
            <button
              type="button"
              class="btn sm"
              disabled={!idle}
              title={idle ? "Summarize the conversation now to make room" : "Waits for this step"}
              onclick={() => void compact()}>Compact now</button
            >
            {#if error}<p class="error" role="alert">{error}</p>{/if}
          </div>
        </Popover>
      </div>
    {/if}
  </span>
{/if}

<style>
  .ring-at {
    position: relative;
    display: inline-flex;
  }
  .ring {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    color: var(--text-2);
  }
  .ring.warn {
    color: var(--warn);
  }
  circle {
    fill: none;
    stroke-width: 2;
  }
  .track {
    stroke: var(--separator);
  }
  .fill {
    stroke: currentColor;
    stroke-linecap: round;
    transform: rotate(-90deg);
    transform-origin: 8px 8px;
  }
  .place {
    position: absolute;
    top: 100%;
    left: 0;
    z-index: 3;
    width: min(300px, 80vw);
    max-height: 70vh;
    overflow-y: auto;
    margin-top: var(--sp-1);
  }
  .place.up {
    top: auto;
    bottom: 100%;
    right: 0;
    left: auto;
    margin: 0 0 var(--sp-1);
  }
  .menu {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: var(--sp-3);
    padding: var(--sp-1);
    font: var(--t-small);
  }
  .total {
    margin: 0;
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    width: 100%;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    justify-content: space-between;
    gap: var(--sp-3);
  }
  li.room {
    color: var(--text-2);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .tokens {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
