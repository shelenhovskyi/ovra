<script lang="ts">
// The person's `!` commands in a conversation (docs/specs/person-commands.md),
// drawn as a terminal would show them: the command after `$`, what it
// printed, and how it ended. A long output shows its end, the rest one press
// away. Copy and Run again sit in the block's corner. A finished one says its
// output goes to the agent with the next message and offers Leave it out; in
// a task, once sent, the transcript shows it as Ovra's note instead, while
// the Coordinator's conversation keeps the block and says it went.
// Run again in Terminal runs the same command in the side's Terminal, in the
// same folder, for what a `!` command cannot do: read the keyboard, or run
// on. It stands out once a command was stopped or timed out.

import StopButton from "../kit/StopButton.svelte";
import type { RunInfo } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { openTerminalIn } from "../terminal/open-in";
import { atOf, endLine, runCopy, taskCommands, took } from "./commands.svelte";
import { errorText } from "./open-task.svelte";

let { runs, agent }: { runs: RunInfo[]; agent: string } = $props();

const { transport, workspace } = useOvra();
const commands = taskCommands(transport);
/** Lines shown before "Show all" opens the rest. */
const SHOWN = 12;
let error = $state<string | null>(null);
/** Runs whose whole output is open. */
let open = $state<number[]>([]);
/** The run whose output was just copied. */
let copied = $state<number | null>(null);

async function act(action: () => Promise<void>): Promise<void> {
  error = null;
  try {
    await action();
  } catch (err) {
    error = errorText(err);
  }
}

function copy(run: RunInfo): void {
  void navigator.clipboard
    ?.writeText(runCopy(run))
    .then(() => {
      copied = run.id;
      setTimeout(() => {
        if (copied === run.id) copied = null;
      }, 1500);
    })
    .catch(() => {
      error = "Could not copy: the clipboard is not available here.";
    });
}

/** The same command in a terminal tab of the side, in the folder it ran in. Asked first, so the panel opens with that tab instead of an empty one. */
function inTerminal(run: RunInfo): void {
  // A run cut short is only typed: the person reads it and presses Enter (round 12, SRE-2).
  const command = cutShort(run) ? { type: run.command } : { run: run.command };
  openTerminalIn("", { ...("session" in run ? { task: run.session } : {}), ...command });
  workspace.setSide({ open: true, tab: "terminal", scope: "project" });
}

/** It was cut short: the terminal is where it can run on, or read the keyboard. */
const cutShort = (run: RunInfo): boolean =>
  run.state.state === "ended" && (run.state.end.kind === "stopped" || run.state.end.kind === "timed_out");

function tone(run: RunInfo): "running" | "ok" | "failed" | "warn" {
  if (run.state.state === "running") return "running";
  const end = run.state.end;
  if (end.kind === "exited") return end.code === 0 ? "ok" : "failed";
  return end.kind === "not_run" ? "warn" : "failed";
}

/** Another command runs there: Run again waits for it. */
const busy = (run: RunInfo): boolean => commands.running(atOf(run));
</script>

<ol class="runs" aria-label="Your commands">
  {#each runs as run (run.id)}
    {@const t = tone(run)}
    {@const all = open.includes(run.id)}
    {@const shown = all ? run.lines : run.lines.slice(-SHOWN)}
    {@const earlier = run.dropped + run.lines.length - shown.length}
    <li class="run" data-testid="command-run">
      <div class="box {t}">
        <div class="head">
          <Icon name="terminal" small />
          <code class="command"><span class="prompt" aria-hidden="true">$</span> {run.command}</code>
          <span class="state {t}" data-testid="command-state">
            {#if run.state.state === "running"}Running{:else}{endLine(run.state.end)} · {took(run.state.ms)}{/if}
          </span>
          <span class="acts">
            {#if run.state.state === "running"}
              <StopButton label={`Stop ${run.command}`} onclick={() => void act(() => commands.stop(atOf(run), run.id))} />
            {:else}
              <button
                type="button"
                class="btn quiet icon sm"
                aria-label="Copy the command, its output and how it ended"
                title={copied === run.id ? "Copied" : "Copy the command, its output and how it ended"}
                onclick={() => copy(run)}><Icon name={copied === run.id ? "check" : "copy"} small /></button
              >
              <button
                type="button"
                class="btn quiet icon sm"
                aria-label="Run it again"
                title={busy(run) ? "Another command runs: stop it or wait for it" : "Run it again"}
                disabled={busy(run)}
                onclick={() => void act(() => commands.run(atOf(run), run.command))}><Icon name="again" small /></button
              >
              {#if !cutShort(run)}
                <button
                  type="button"
                  class="btn quiet icon sm"
                  aria-label="Run again in Terminal"
                  title="Run it again from the start in a terminal, where it can read the keyboard"
                  onclick={() => void inTerminal(run)}><Icon name="terminal" small /></button
                >
              {/if}
            {/if}
          </span>
        </div>
        {#if run.state.state === "ended" && run.state.end.kind === "not_run"}
          <p class="why">{run.state.end.reason}</p>
        {/if}
        {#if run.lines.length > 0}
          <pre class="out" class:all>{#if earlier > 0}<span class="cut">… {earlier} earlier lines</span>
{/if}{shown.join("\n")}</pre>
          {#if !all && run.lines.length > SHOWN}
            <button type="button" class="more" onclick={() => (open = [...open, run.id])}
              >Show all {run.lines.length} lines</button
            >
          {/if}
        {:else if run.state.state === "ended" && run.state.end.kind !== "not_run"}
          <p class="out empty">No output</p>
        {/if}
        {#if run.state.state === "ended"}
          <div class="foot">
            {#if cutShort(run)}
              <button type="button" class="btn sm" onclick={() => void inTerminal(run)}
                title="Types it in a terminal; press Enter there to run it"
                ><Icon name="terminal" small />Put in Terminal</button
              >
            {/if}
            {#if run.to_agent === "waits"}
              <span>Goes to {agent} with your next message</span>
              <button type="button" class="btn quiet sm" onclick={() => void act(() => commands.leaveOut(atOf(run), run.id))}
                >Leave it out</button
              >
            {:else if run.to_agent === "sent"}
              <span>Went to {agent} with your message</span>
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
  /* A terminal's look: the person's own command, not the agent's words. */
  .box {
    overflow: hidden;
    background: var(--s1);
    border: 1px solid var(--separator);
    border-left: 3px solid var(--warn);
    border-radius: var(--r-lg);
  }
  .box.failed {
    border-left-color: var(--danger);
  }
  .box.ok {
    border-left-color: var(--ok);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1) var(--sp-2);
    padding: var(--sp-1) var(--sp-2) var(--sp-1) var(--sp-3);
    min-height: calc(var(--ctl-sm) + var(--sp-2));
    color: var(--text-2);
  }
  .command {
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
    font-size: 13px;
    color: var(--text);
    overflow-wrap: anywhere;
  }
  .prompt {
    color: var(--warn);
    font-weight: 600;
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
  .acts {
    display: inline-flex;
    gap: var(--sp-1);
  }
  .why {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-small);
    background: var(--warn-soft);
    border-top: 1px solid var(--separator);
  }
  /* It grows rather than scrolls once all of it is open: one scroll for the conversation. */
  .out {
    max-height: 16em;
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    overflow: auto;
    font-family: var(--mono);
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--text);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    background: var(--s0);
    border-top: 1px solid var(--separator);
  }
  .out.all {
    max-height: none;
  }
  .out.empty {
    font: var(--t-small);
    color: var(--text-2);
  }
  .cut {
    color: var(--text-2);
  }
  .more {
    display: block;
    width: 100%;
    padding: var(--sp-1) var(--sp-3);
    font: var(--t-small);
    color: var(--accent);
    text-align: left;
    background: none;
    border: 0;
    border-top: 1px solid var(--separator);
    cursor: pointer;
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
