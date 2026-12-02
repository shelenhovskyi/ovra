<script lang="ts">
// Settings > Extras: Ovra answers an agent's question with its own
// recommendation after 30 minutes without an answer
// (docs/specs/deferred-questions.md). Off by default; the core keeps it.
import { untrack } from "svelte";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport } = useOvra();
let on = $state<boolean | null>(null);
let error = $state<string | null>(null);

$effect(() =>
  untrack(() => {
    void transport.call({ method: "board.take_recommended" }).then(
      ({ data }) => (on = data.on),
      () => undefined,
    );
  }),
);

async function set(value: boolean): Promise<void> {
  error = null;
  try {
    on = (await transport.call({ method: "board.set_take_recommended", params: { on: value } })).data.on;
  } catch (err) {
    error = err instanceof CoreError ? err.error.message : String(err);
  }
}
</script>

{#if on !== null}
  <div class="xrow">
    <span class="text">
      <label for="take-recommended">Take the recommended answer after 30 minutes</label>
      <span class="hint" id="take-recommended-why">
        When nobody answers an agent's question. Never for approvals or choices only you can make.
      </span>
    </span>
    <input
      id="take-recommended"
      type="checkbox"
      role="switch"
      checked={on}
      onchange={(event) => void set(event.currentTarget.checked)}
      aria-describedby="take-recommended-why"
      data-testid="take-recommended"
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
