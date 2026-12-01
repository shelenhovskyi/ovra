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

<p class="field">
  <span>System notifications</span>
  <strong data-testid="notifications-state"
    >{{ granted: "On", denied: "Blocked", default: "Off", unsupported: "Not available here" }[permission]}</strong
  >
</p>
{#if permission === "default"}
  <button type="button" class="btn primary" onclick={() => void turnOn()}>Turn on</button>
{:else if permission === "denied"}
  <p class="note">Allow them for Ovra in your system's settings.</p>
{/if}
<p class="note">Only while Ovra is in the background.</p>
<DoneSoundField />

<style>
  .field {
    display: flex;
    gap: var(--sp-3);
    max-width: 480px;
    margin: 0;
  }
  .field span {
    min-width: 160px;
    color: var(--text-2);
  }
  .field strong {
    font-weight: 500;
  }
  .note {
    margin: 0;
    font: var(--t-small);
    color: var(--text-2);
  }
</style>
