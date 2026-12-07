<script lang="ts">
// Settings > Extras: the app window's Web Inspector, to read its console when
// something breaks. Off by default; turning it on opens it once. Shown only in
// the app window, whose build can have one (`app/src/devtools.rs`).
import { agentPrefs } from "../agents/prefs.svelte";
import { useOvra } from "../shell/context";

const { transport } = useOvra();

function set(on: boolean): void {
  agentPrefs.webInspector = on;
  void transport.setDevtools?.(on, on).catch(() => {});
}
</script>

{#if transport.setDevtools}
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
