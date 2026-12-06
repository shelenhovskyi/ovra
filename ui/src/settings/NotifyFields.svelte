<script lang="ts">
// Whether Ovra shows system notifications while it is behind, and the done
// sound. On by default; where the system asks by itself (the Mac app), Ovra
// asks the first time something needs the person, or when they turn it on
// here. A hint only where there is something to do about them.
import { notifyPrefs, type Permission, refreshPermission, systemNotifications } from "../notify/system.svelte";
import { useOvra } from "../shell/context";
import DoneSoundField from "./DoneSoundField.svelte";

const { transport } = useOvra();
// svelte-ignore state_referenced_locally
const system = systemNotifications(transport);
let permission = $state<Permission>(system.permission());

$effect(() => {
  void refreshPermission(transport).then(() => (permission = system.permission()));
});

async function ask(): Promise<void> {
  permission = await system.request();
}

async function onchange(event: Event & { currentTarget: HTMLInputElement }): Promise<void> {
  notifyPrefs.system = event.currentTarget.checked;
  if (notifyPrefs.system && system.permission() === "default") await ask();
}
</script>

<div class="xrow">
  <span class="text">
    <label for="system-notify" title="Shown while Ovra is in the background">System notifications</label>
    {#if permission === "unsupported"}
      <span class="hint">Not available here.</span>
    {:else if notifyPrefs.system && permission === "denied"}
      <span class="hint" data-testid="notifications-blocked">Blocked in the system's settings.</span>
    {/if}
  </span>
  {#if notifyPrefs.system && permission === "denied" && system.openSettings}
    <button type="button" class="btn sm" onclick={() => system.openSettings?.()} data-testid="notifications-settings"
      >Allow</button
    >
  {/if}
  <!-- A page asks only from a click: on, but never asked. -->
  {#if notifyPrefs.system && permission === "default" && !system.asksItself}
    <button type="button" class="btn sm" onclick={() => void ask()}>Allow</button>
  {/if}
  <input
    id="system-notify"
    type="checkbox"
    role="switch"
    checked={notifyPrefs.system && permission !== "unsupported"}
    disabled={permission === "unsupported"}
    {onchange}
    data-testid="notifications-state"
  />
</div>
<DoneSoundField />
