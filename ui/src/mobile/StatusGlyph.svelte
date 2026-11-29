<script lang="ts">
// One status, drawn: a spinner, a dot, a tick or a ring. Decorative; the
// word next to it says the same. Stands in for the shared kit's
// `kit/StatusGlyph.svelte` until it lands on main.
import type { StatusKind } from "./status";

let { kind, still = false }: { kind: StatusKind; still?: boolean } = $props();
</script>

<span class="st {kind}" class:still aria-hidden="true"></span>

<style>
  .st {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    display: inline-block;
    position: relative;
    flex: none;
    box-sizing: border-box;
  }
  .working {
    border: 2px solid var(--accent-soft);
    border-top-color: var(--accent);
  }
  .needs-you {
    background: var(--warn);
    box-shadow: 0 0 0 4px var(--warn-soft);
  }
  .ready {
    background: var(--accent);
  }
  .ready::after,
  .done::after {
    content: "";
    position: absolute;
    left: 4.5px;
    top: 2px;
    width: 3px;
    height: 6px;
    border: solid var(--accent-ink);
    border-width: 0 2px 2px 0;
    transform: rotate(45deg);
  }
  .done {
    border: 1.5px solid var(--text-3);
  }
  .done::after {
    border-color: var(--text-3);
    left: 3.5px;
    top: 1px;
  }
  .failed {
    background: var(--danger-soft);
    border: 1.5px solid var(--danger);
  }
  @media (prefers-reduced-motion: no-preference) {
    .working:not(.still) {
      animation: spin 1.1s linear infinite;
    }
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
