<script lang="ts">
// Ovra outside its window, in the desktop app: keeps the menu-bar icon and
// the Dock badge on what waits, hands the app the person's shortcut, and
// opens what the person picks in the icon's menu. Nothing on the page.
import { agentSessions } from "../agents/sessions.svelte";
import { liveNeeds } from "../needs/live.svelte";
import { showNeed } from "../needs/walk.svelte";
import { useOvra } from "../shell/context";
import { attentionOf } from "./attention";
import { outsidePrefs } from "./prefs.svelte";

const { transport, workspace } = useOvra();
const needs = liveNeeds(transport);
const sessions = agentSessions(transport);

const attention = $derived(
  attentionOf(needs.list, [...sessions.byId.values()], sessions.closed, {
    icon: outsidePrefs.icon,
    badge: outsidePrefs.badge,
  }),
);

/** What the app shows now, so an unchanged list is not sent again. */
let sent = "";
$effect(() => {
  const text = JSON.stringify(attention);
  if (!transport.setAttention || text === sent) return;
  sent = text;
  transport.setAttention(attention).catch(() => {
    // The icon keeps its last state; the window still counts in its title.
    sent = "";
  });
});

$effect(() => {
  const keys = outsidePrefs.shortcut;
  transport.setGlobalShortcut?.(keys).catch((err: unknown) => {
    outsidePrefs.shortcutError = err instanceof Error ? err.message : String(err);
  });
});

$effect(() =>
  transport.onOpenNeed?.((key) => {
    const need = needs.list.find((n) => n.key === key);
    if (need) void showNeed(workspace, need);
  }),
);
</script>
