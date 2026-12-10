<script lang="ts">
// Settings > About > Updates (docs/specs/updates.md), in a release build
// only: the channel, when Ovra last looked, and Check now. A failed look
// says why here and nowhere else.
import { pastText } from "../kit/time";
import type { UpdateChannel } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { updates } from "./update.svelte";

const { transport } = useOvra();
const store = updates(transport);
const state = $derived(store.state);

const BETA_TIP =
  "Earlier builds, a few days before Stable. Going back to Stable waits for a Stable build newer than this one.";

function when(): string | null {
  if (state?.busy) return "Looking…";
  if (state?.problem) return state.problem;
  if (state?.ready) return `${state.ready.version} is ready: restart from the top bar.`;
  if (state?.checked_at_ms !== undefined) return `Up to date, looked ${pastText(state.checked_at_ms, Date.now())}.`;
  return null;
}
</script>

{#if state?.available}
  <label class="field" data-testid="about-updates">
    <span>Updates</span>
    <select
      value={state.channel}
      title={state.channel === "beta" ? BETA_TIP : undefined}
      onchange={(e) => void store.setChannel(e.currentTarget.value as UpdateChannel)}
      data-testid="update-channel"
    >
      <option value="stable">Stable</option>
      <option value="beta" title={BETA_TIP}>Beta</option>
    </select>
    <button type="button" class="btn sm" disabled={state.busy} onclick={() => void store.check()} data-testid="update-check"
      >Check now</button
    >
  </label>
  {#if when()}<p class="note" data-testid="update-said">{when()}</p>{/if}
{/if}

<style>
  .field {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    margin: 0 0 var(--sp-2);
  }
  .field span {
    min-width: 160px;
    color: var(--text-2);
  }
  select {
    box-sizing: border-box;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  .note {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
