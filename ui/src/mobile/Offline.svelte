<script lang="ts">
// The computer does not answer and nothing was loaded yet: say so, and keep
// trying underneath (the transport retries; the app opens once it answers).
import { loadReached, reachedWords } from "./offline";

let { reload = () => location.reload() }: { reload?: () => void } = $props();

const reached = reachedWords(loadReached(), Date.now());
</script>

<section class="page center" aria-labelledby="offline-title" data-testid="phone-offline">
  <h1 id="offline-title">Can't reach your computer</h1>
  <p>It may be off, asleep or on another network. Ovra opens here once it answers.</p>
  {#if reached}<p class="hint">{reached}</p>{/if}
  <button type="button" class="btn" onclick={reload}>Try again</button>
</section>

<style>
  .page {
    flex: 1;
    overflow-y: auto;
    padding: max(var(--sp-4), env(safe-area-inset-top)) var(--sp-4) max(var(--sp-6), env(safe-area-inset-bottom));
  }
  .center {
    text-align: center;
    padding-top: 20vh;
  }
  h1 {
    font: var(--t-title1);
  }
  p {
    color: var(--text-2);
    margin-inline: auto;
    max-width: 32ch;
  }
  .hint {
    font: var(--t-small);
  }
</style>
