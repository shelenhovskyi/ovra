<script lang="ts">
// Settings > Extras: the app window's Web Inspector, to read its console when
// something breaks. Off by default; turning it on opens it once. Shown only
// where the build has one (`app/src/devtools.rs`): the app asks once, keeping
// what the switch says.
import { untrack } from "svelte";
import { agentPrefs } from "../agents/prefs.svelte";
import { useOvra } from "../shell/context";

const { transport } = useOvra();
/** Whether this window's build has an inspector; unknown until the app says. */
let has = $state(false);
$effect(() => {
  let gone = false;
  void transport
    .setDevtools?.(
      untrack(() => agentPrefs.webInspector),
      false,
    )
    .then(
      (yes) => {
        if (!gone) has = yes;
      },
      () => {},
    );
  return () => {
    gone = true;
  };
});

function set(on: boolean): void {
  agentPrefs.webInspector = on;
  void transport.setDevtools?.(on, on).catch(() => {});
}
</script>

{#if has}
  <div class="xrow">
    <span class="text">
      <label for="web-inspector">Web Inspector</label>
      <span class="hint" id="web-inspector-why">The window's console and elements, for when something breaks.</span>
    </span>
    <input
      id="web-inspector"
      type="checkbox"
      role="switch"
      checked={agentPrefs.webInspector}
      onchange={(event) => set(event.currentTarget.checked)}
      aria-describedby="web-inspector-why"
      data-testid="web-inspector-switch"
    />
  </div>
{/if}
