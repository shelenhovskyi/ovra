<script lang="ts">
// Whether Ovra may show system notifications, and the done sound: the old
// UI's Notifications pane and the board's General page show the same fields.
import { listCommands } from "../keys/commands";
import DoneSoundField from "./DoneSoundField.svelte";

let permission = $state(notificationPermission());

function notificationPermission(): NotificationPermission | "unsupported" {
  return typeof Notification === "undefined" ? "unsupported" : Notification.permission;
}

async function turnOn(): Promise<void> {
  await listCommands()
    .find((c) => c.id === "notify.enable_system")
    ?.run();
  permission = notificationPermission();
}
</script>

<div class="xrow">
  <span class="text">
    <span id="notify-label">System notifications</span>
    <span class="hint"
      >{permission === "denied" ? "Allow them for Ovra in your system's settings." : "Only while Ovra is in the background."}</span
    >
  </span>
  {#if permission === "default"}
    <button type="button" class="btn sm" aria-describedby="notify-label" onclick={() => void turnOn()}>Turn on</button>
  {:else}
    <strong class="state" data-testid="notifications-state"
      >{{ granted: "On", denied: "Blocked", default: "Off", unsupported: "Not available here" }[permission]}</strong
    >
  {/if}
</div>
<DoneSoundField />

<style>
  .state {
    color: var(--text-2);
    font-weight: 400;
  }
</style>
