<script lang="ts">
// A project's mark (docs/specs/several-projects.md): two letters unlike any
// other open project's, in the project's own colour, the only place that
// colour shows. Its name is in the tooltip; the text beside it, or the label of what holds it, says it to screen readers.
import type { Project } from "../lib/protocol";
import { openProjects, projectTitle } from "./open-projects.svelte";

let { project, small = false }: { project: Project; small?: boolean } = $props();
const hue = $derived(openProjects().hue(project.id));
</script>

<span class="pmark" class:small style:--hue={hue} title={projectTitle(project)} aria-hidden="true">{openProjects().mark(project)}</span>

<style>
  .pmark {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 22px;
    height: 22px;
    color: oklch(0.8 0.11 var(--hue));
    font-size: 11px;
    font-weight: 700;
    /* The letters sit in the middle of the square, whatever line height the row around it has. */
    line-height: 1;
    letter-spacing: -0.02em;
    background: oklch(0.8 0.11 var(--hue) / 0.16);
    border-radius: var(--r-xs);
  }
  .small {
    width: 18px;
    height: 18px;
    font-size: 10px;
  }
  :global(:root[data-scheme="light"]) .pmark {
    color: oklch(0.45 0.13 var(--hue));
    background: oklch(0.6 0.13 var(--hue) / 0.16);
  }
  @media (forced-colors: active) {
    .pmark {
      border: 1px solid CanvasText;
    }
  }
</style>
