<script lang="ts">
// Settings > General, in the desktop app only: Open at login and Keep running
// when closed (`app/src/background.rs`), so scheduled tasks run while the
// window is closed. Both off until the person turns them on.
import { untrack } from "svelte";
import type { LaunchSettings } from "../lib/transport";
import { useOvra } from "../shell/context";

const { transport } = useOvra();
let shown = $state<LaunchSettings | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);

$effect(() => {
  let gone = false;
  void untrack(() => transport.launchSettings)?.().then(
    (now) => {
      if (!gone) shown = now;
    },
    () => {},
  );
  return () => {
    gone = true;
  };
});

async function change(part: Partial<LaunchSettings>, input: HTMLInputElement): Promise<void> {
  const launch = transport.launchSettings;
  if (!launch || busy) return;
  busy = true;
  error = null;
  try {
    shown = await launch(part);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
    // The switch the person pressed goes back to what the app keeps.
    input.checked = !input.checked;
  } finally {
    busy = false;
  }
}
</script>

{#if shown}
  <div class="xrow">
    <span class="text">
      <label for="background-login">Open at login</label>
    </span>
    <input
      id="background-login"
      type="checkbox"
      role="switch"
      checked={shown.login}
      disabled={busy}
      onchange={(e) => void change({ login: e.currentTarget.checked }, e.currentTarget)}
      data-testid="background-login"
    />
  </div>
  <div class="xrow">
    <span class="text">
      <label for="background-stay">Keep running when closed</label>
      <span class="hint" id="background-stay-why">Scheduled tasks run while the window is closed.</span>
    </span>
    <input
      id="background-stay"
      type="checkbox"
      role="switch"
      checked={shown.stay}
      disabled={busy}
      onchange={(e) => void change({ stay: e.currentTarget.checked }, e.currentTarget)}
      aria-describedby="background-stay-why"
      data-testid="background-stay"
    />
  </div>
  {#if error}
    <p class="error" role="alert" data-testid="background-error">{error}</p>
  {/if}
{/if}

<style>
  .error {
    margin: 0;
    color: var(--danger);
  }
</style>
