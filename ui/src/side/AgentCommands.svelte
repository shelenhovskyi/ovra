<script lang="ts">
// The commands a task's agents ran, as a terminal's history to read: the
// command, the first line it printed, and all of it on press.
import type { AgentMessage } from "../lib/protocol";
import { agentCommands, firstLine } from "./commands";

let { messages }: { messages: readonly AgentMessage[] } = $props();

const commands = $derived(agentCommands(messages));
/** The commands the person opened to read all they printed. */
let open = $state<string[]>([]);

function toggle(id: string): void {
  open = open.includes(id) ? open.filter((o) => o !== id) : [...open, id];
}
</script>

<div class="commands" data-testid="agent-commands">
  {#if commands.length === 0}
    <p class="line">It has not run a command yet. Your own shells are under Your project.</p>
  {:else}
    <p class="line">What its agent ran, read only. Your own shells are under Your project.</p>
    <ol>
      {#each commands as c (c.id)}
        {@const shown = open.includes(c.id)}
        <li class:failed={c.failed}>
          <button type="button" class="row" aria-expanded={shown} onclick={() => toggle(c.id)}>
            <span class="prompt" aria-hidden="true">$</span>
            <code class="cmd" class:whole={shown}>{c.command}</code>
            {#if !shown}<span class="out">{c.failed ? "Failed: " : ""}{firstLine(c.output)}</span>{/if}
          </button>
          {#if shown && c.output !== null}<pre>{c.output || "Printed nothing."}</pre>{/if}
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .commands {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
  }
  .line {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  ol {
    display: flex;
    flex-direction: column;
    margin: 0 calc(-1 * var(--sp-2));
    padding: 0;
    list-style: none;
  }
  .row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0 var(--sp-2);
    width: 100%;
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-sm);
  }
  .row:hover {
    background: var(--s2);
  }
  .prompt {
    color: var(--text-3);
    font: 400 13px / 18px var(--mono);
  }
  .cmd,
  .out {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .cmd {
    font: 400 13px / 18px var(--mono);
  }
  .cmd.whole {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .out {
    grid-column: 2;
    color: var(--text-2);
    font: 400 12px / 16px var(--mono);
  }
  .failed .out {
    color: var(--danger);
  }
  pre {
    max-height: 16em;
    margin: var(--sp-1) var(--sp-2) var(--sp-2) calc(var(--sp-2) + 1ch + var(--sp-2));
    padding: var(--sp-2);
    overflow: auto;
    color: var(--text);
    font: 400 12px / 17px var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    background: var(--s2);
    border-radius: var(--r-sm);
  }
</style>
