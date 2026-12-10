<script lang="ts">
// Settings > About: Ovra copies its database once a day, quietly; this line
// says when it last did and opens the folder.
import { pastText } from "../kit/time";
import type { BackupState } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { revealLabel } from "../tree/ops";

const { transport } = useOvra();
let state = $state<BackupState | null>(null);

$effect(() => {
  const off = transport.onEvent((event) => {
    if (event.type === "info.backups") state = event.data;
  });
  transport.call({ method: "info.backups" }).then(
    (r) => {
      state = r.data;
    },
    () => {},
  );
  return off;
});

function last(ms: number): string {
  const when = pastText(ms, Date.now());
  return /^\d/.test(when) ? `today ${when}` : when;
}
</script>

{#if state?.on}
  <p class="field" data-testid="about-backups">
    <span>Backups</span>
    <strong>daily{#if state.last_ms !== undefined}, last {last(state.last_ms)}{/if}</strong>
    <button type="button" class="btn sm" onclick={() => void transport.call({ method: "info.show_backups" }).catch(() => {})}
      >{revealLabel()}</button
    >
  </p>
{/if}
