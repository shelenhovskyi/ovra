<script lang="ts">
// The person's `!` commands at the end of a task's conversation
// (docs/specs/person-commands.md): each shows its command, Running with Stop
// or how it ended, and the last lines of its output. A finished one says its
// output goes to the agent with the next message and offers Leave it out;
// once sent, the transcript shows it as Ovra's note instead.

import type { RunInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { endLine, taskCommands, took } from "./commands.svelte";
import { errorText } from "./open-task.svelte";

let { runs, agent }: { runs: RunInfo[]; agent: string } = $props();

const commands = taskCommands(useOvra().transport);
/** Lines shown before "N earlier lines" folds the rest away. */
const SHOWN = 12;
let error = $state<string | null>(null);

async function act(action: () => Promise<void>): Promise<void> {
  error = null;
  try {
    await action();
  } catch (err) {
    error = errorText(err);
  }
}

function tone(run: RunInfo): "running" | "ok" | "failed" | "warn" {
  if (run.state.state === "running") return "running";
  const end = run.state.end;
  if (end.kind === "exited") return end.code === 0 ? "ok" : "failed";
  return end.kind === "not_run" ? "warn" : "failed";
}
</script>

<ol class="runs" aria-label="Your commands">
  {#each runs as run (run.id)}
    {@const t = tone(run)}
    {@const earlier = run.dropped + Math.max(0, run.lines.length - SHOWN)}
    <li class="run" data-testid="command-run">
      <p class="who">You ran</p>
      <div class="box">
        <div class="head">
          <code class="command">$ {run.command}</code>
          <span class="state {t}" data-testid="command-state">
            {#if run.state.state === "running"}Running{:else}{endLine(run.state.end)} · {took(run.state.ms)}{/if}
          </span>
          {#if run.state.state === "running"}
            <button type="button" class="btn sm" onclick={() => void act(() => commands.stop(run.session, run.id))}>Stop</button>
          {/if}
        </div>
        {#if run.state.state === "ended" && run.state.end.kind === "not_run"}
          <p class="why">{run.state.end.reason}</p>
        {/if}
        {#if run.lines.length > 0}
          <pre class="out">{#if earlier > 0}<span class="earlier">… {earlier} earlier lines
</span>{/if}{run.lines.slice(-SHOWN).join("\n")}</pre>
        {/if}
        {#if run.state.state === "ended"}
          <div class="foot">
            {#if run.to_agent === "waits"}
              <span>Goes to {agent} with your next message</span>
              <button type="button" class="btn quiet sm" onclick={() => void act(() => commands.leaveOut(run.session, run.id))}
                >Leave it out</button
              >
            {:else}
              <span>Left out: {agent} won't see it</span>
            {/if}
          </div>
        {/if}
      </div>
    </li>
  {/each}
</ol>
{#if error}<p class="error" role="alert">{error}</p>{/if}

<style>
  .runs {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .who {
    margin: 0 0 var(--sp-1);
    font: var(--t-small);
    color: var(--text-2);
  }
  .box {
    overflow: hidden;
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-lg);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1) var(--sp-3);
    padding: var(--sp-2) var(--sp-3);
  }
  .command {
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .state {
    font: var(--t-small);
    white-space: nowrap;
  }
  .state.running {
    color: var(--accent);
  }
  .state.ok {
    color: var(--ok);
  }
  .state.failed {
    color: var(--danger);
  }
  .state.warn {
    color: var(--warn);
  }
  .why {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-small);
    background: var(--warn-soft);
    border-top: 1px solid var(--separator);
  }
  .out {
    max-height: 16em;
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    overflow: auto;
    font-family: var(--mono);
    font-size: 13px;
    color: var(--text-2);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    border-top: 1px solid var(--separator);
  }
  .earlier {
    color: var(--text-3);
  }
  .foot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1) var(--btn-gap);
    padding: var(--sp-1) var(--sp-3);
    font: var(--t-small);
    color: var(--text-2);
    border-top: 1px solid var(--separator);
  }
  .error {
    margin: var(--sp-2) 0 0;
    font: var(--t-small);
    color: var(--danger);
  }
</style>
