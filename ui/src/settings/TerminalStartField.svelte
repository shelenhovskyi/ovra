<script lang="ts">
// Settings > Agents > Extra features: start Claude in a terminal instead of
// `claude -p` (`docs/specs/claude-terminal-fallback.md`). Off by default;
// shown only where the runtime can do it. The core keeps the choice.
import { untrack } from "svelte";
import { providers } from "../agents/providers.svelte";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport } = useOvra();
const names = providers(transport);
const offered = $derived(names.info("claude")?.terminal !== undefined);

let on = $state<boolean | null>(null);
let error = $state<string | null>(null);

$effect(() =>
  untrack(() => {
    void transport.call({ method: "agents.terminal" }).then(
      ({ data }) => (on = data.on),
      () => undefined,
    );
    return transport.onEvent((event) => {
      if (event.type === "agents.terminal_changed") on = event.data.on;
    });
  }),
);

async function set(value: boolean): Promise<void> {
  error = null;
  try {
    on = (await transport.call({ method: "agents.set_terminal", params: { on: value } })).data.on;
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
}
</script>

{#if offered && on !== null}
  <div class="terminal-start">
    <label class="check">
      <input
        type="checkbox"
        role="switch"
        checked={on}
        onchange={(event) => void set(event.currentTarget.checked)}
        aria-describedby="agent-terminal-start-why"
        data-testid="terminal-start"
      />
      Start {names.name()} in a terminal
    </label>
    <p class="hint" id="agent-terminal-start-why">
      Use this if {names.name()} stops counting tasks against your plan. It then asks in its own terminal, and
      tasks run only in a separate copy.
    </p>
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .terminal-start {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    max-width: 480px;
    margin-top: var(--sp-3);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .hint {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
