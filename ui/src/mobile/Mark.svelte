<script lang="ts">
// A project's mark on the phone: its two letters on its colour, as in the
// computer's list (shell/ProjectMark.svelte). The phone keeps no colours of
// its own, so each project takes the hue of its place in the list. The name
// beside it says it to screen readers.
import type { Project } from "../lib/protocol";
import { HUES, projectMark } from "../shell/open-projects.svelte";

let { projects, id, big = false }: { projects: readonly Project[]; id: string | undefined; big?: boolean } = $props();
const index = $derived(projects.findIndex((p) => p.id === id));
const hue = $derived(HUES[Math.max(0, index) % HUES.length] ?? 0);
</script>

{#if index >= 0}<span class="mark" class:big style:--hue={hue} aria-hidden="true">{projectMark(projects[index]?.name ?? "")}</span>{/if}

<style>
  .mark {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 1rem;
    height: 1rem;
    border-radius: 4px;
    background: oklch(0.62 0.12 var(--hue));
    color: #fff;
    font: 700 0.5rem / 1 var(--font);
    vertical-align: middle;
    position: relative;
    top: -1px;
  }
  .big {
    width: 2rem;
    height: 2rem;
    border-radius: 9px;
    font-size: 0.75rem;
    top: 0;
  }
  @media (forced-colors: active) {
    .mark {
      border: 1px solid CanvasText;
    }
  }
</style>
