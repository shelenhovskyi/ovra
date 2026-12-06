<script lang="ts">
// A task's agent terminals (`term_open`) in its Terminal tab: live, one at a
// time. Typing in one takes it over; the agent's keys wait until "Give
// back". "Commands" goes to what the agents ran with their Bash.
import type { SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { agentTerminals } from "./agent-terminals.svelte";

let { sessions, oncommands }: { sessions: readonly SessionId[]; oncommands: () => void } = $props();

const { transport } = useOvra();
const store = agentTerminals(transport);
const live = $derived(store.of(sessions));
/** The terminal picked; the newest when none is, or it closed. */
let picked = $state<string | null>(null);
const shown = $derived(live.find((t) => t.terminal.id === picked) ?? live[live.length - 1]);
</script>

{#if shown}
  {@const { terminal, view } = shown}
  <div class="pane" data-testid="agent-terminal">
    <div class="head">
      {#if live.length > 1}
        <div class="pick" role="group" aria-label="Agent terminals">
          {#each live as each (each.terminal.id)}
            <button
              type="button"
              class="btn sm quiet"
              aria-pressed={each === shown}
              title={each.terminal.command}
              onclick={() => (picked = each.terminal.id)}>{each.terminal.description}</button
            >
          {/each}
        </div>
      {:else}
        <span class="name" title={terminal.command}>{terminal.description}</span>
      {/if}
      <span class="gap"></span>
      <button
        type="button"
        class="btn sm"
        title={terminal.taken
          ? "You type here; the agent waits until you give it back"
          : "The agent types here; type in it yourself to take it over"}
        onclick={() => store.take(terminal, !terminal.taken)}>{terminal.taken ? "Give back" : "Take over"}</button
      >
      <button type="button" class="btn sm quiet" onclick={oncommands}>Commands</button>
      <button
        type="button"
        class="btn sm quiet icon"
        aria-label="Close {terminal.description}"
        title="Stop it and close"
        onclick={() => store.close(terminal)}><Icon name="close" small /></button
      >
    </div>
    <!-- Loaded when first shown: xterm stays out of the window's first load. -->
    {#await import("./TerminalView.svelte") then { default: TerminalView }}
      {#key view.key}
        <TerminalView
          session={view}
          sessions={store.sessions}
          screenReader={false}
          hint="agent-terminal-hint"
          visible={true}
          onleave={() => {}}
          onterminal={() => {}}
        />
      {/key}
    {/await}
    <p id="agent-terminal-hint" class="sr-only">Shift+Tab leaves the terminal.</p>
  </div>
{/if}

<style>
  .pane {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--gap-ctl);
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-small);
  }
  .pick {
    display: flex;
    gap: var(--sp-1);
    min-width: 0;
    overflow-x: auto;
  }
  .pick [aria-pressed="true"] {
    background: var(--s3);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    font-weight: 500;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .gap {
    flex: 1;
  }
  .pane > :global(.xterm-host) {
    flex: 1;
    min-height: 0;
  }
  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
