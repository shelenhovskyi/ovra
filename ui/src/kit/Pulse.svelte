<script lang="ts">
// One line that says something is under way and for how long: pulsing dots,
// the word, and the seconds once there is one. A turn that takes a while
// never looks frozen. Each new word counts from zero, unless `since` (ms)
// says when it began.
import { elapsed } from "./time";

let { word, since }: { word: string; since?: number } = $props();

let start = $state(Date.now());
let now = $state(Date.now());

$effect.pre(() => {
  void word;
  start = since ?? Date.now();
  now = Date.now();
});
$effect(() => {
  const timer = setInterval(() => {
    now = Date.now();
  }, 1000);
  return () => clearInterval(timer);
});
const time = $derived(now - start >= 1000 ? elapsed(now - start) : "");
</script>

<span class="live" data-testid="pulse">
  <span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>
  <span class="what">{word}</span>
  {#if time}<span class="time">· {time}</span>{/if}
</span>

<style>
  .live {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    font-size: var(--fs-ui);
    color: var(--text-2);
    min-width: 0;
  }
  /* What runs now is the line to watch: full ink, its time stays quiet. */
  .what {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .time {
    flex: none;
    font-variant-numeric: tabular-nums;
  }
  .dots {
    display: inline-flex;
    gap: var(--sp-1);
    flex: none;
  }
  .dots i {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
    animation: pulse 1.2s ease-in-out infinite;
  }
  .dots i:nth-child(2) {
    animation-delay: 0.2s;
  }
  .dots i:nth-child(3) {
    animation-delay: 0.4s;
  }
  @keyframes pulse {
    0%,
    80%,
    100% {
      opacity: 0.25;
    }
    40% {
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .dots i {
      animation: none;
      opacity: 0.6;
    }
  }
  @media (forced-colors: active) {
    .dots i {
      background: CanvasText;
    }
  }
</style>
