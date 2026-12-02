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
  <div class="xrow terminal-start">
    <span class="text">
      <label for="agent-terminal-start">Start {names.name()} in a terminal</label>
      <span class="hint" id="agent-terminal-start-why">
        If tasks stop counting against your plan. It asks in its own terminal; tasks run only in a copy.
      </span>
    </span>
    <input
      id="agent-terminal-start"
      type="checkbox"
      role="switch"
      checked={on}
      onchange={(event) => void set(event.currentTarget.checked)}
      aria-describedby="agent-terminal-start-why"
      data-testid="terminal-start"
    />
    {#if error}<p class="error" role="alert">{error}</p>{/if}
  </div>
{/if}

<style>
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
