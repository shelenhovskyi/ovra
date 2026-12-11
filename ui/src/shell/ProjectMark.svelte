<script lang="ts">
// A project's mark (docs/specs/several-projects.md, project-icons.md): its
// icon (picked by the person, else found in its repository) or two letters
// unlike any other open project's, in the project's own colour. Its name is
// in the tooltip; the text beside it, or the label of what holds it, says it
// to screen readers.

import type { Project } from "../lib/protocol";
import { shapes } from "../list/KindIcon.svelte";
import { openProjects, projectTitle } from "./open-projects.svelte";
import { projectIcons } from "./project-icon.svelte";

let {
  project,
  small = false,
  large = false,
}: {
  project: Project;
  small?: boolean;
  /** The project rail's avatar (list/rail/Rail.svelte). */
  large?: boolean;
} = $props();
const hue = $derived(openProjects().hue(project.id));
const drawn = $derived(projectIcons().drawn(project.id));
</script>

<span
  class="pmark"
  class:small
  class:large
  class:picture={drawn && "src" in drawn}
  style:--hue={hue}
  title={projectTitle(project)}
  aria-hidden="true"
  >{#if drawn && "src" in drawn}<img src={drawn.src} alt="" draggable="false" />{:else if drawn && "symbol" in drawn}{#key drawn.symbol}<svg
        class="symbol"
        viewBox="0 0 24 24"
        focusable="false"
        {@attach shapes(drawn.symbol)}
      ></svg>{/key}{:else if drawn && "emoji" in drawn}<span class="emoji">{drawn.emoji}</span>{:else}{openProjects().mark(
      project,
    )}{/if}</span
>

<style>
  .pmark {
    display: inline-grid;
    flex: none;
    place-items: center;
    width: 22px;
    height: 22px;
    overflow: hidden;
    color: oklch(0.8 0.11 var(--hue));
    font-size: 11px;
    font-weight: 700;
    /* The letters sit in the middle of the square, whatever line height the row around it has. */
    line-height: 1;
    letter-spacing: -0.02em;
    background: oklch(0.8 0.11 var(--hue) / 0.16);
    border-radius: var(--r-xs);
  }
  .large {
    width: 32px;
    height: 32px;
    border-radius: var(--r-sm);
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
  /* A picture is the whole square, as an app's icon is. */
  .pmark.picture {
    background: transparent;
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .symbol {
    width: 14px;
    height: 14px;
    fill: none;
    stroke: currentColor;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .small .symbol {
    width: 12px;
    height: 12px;
  }
  .large .symbol {
    width: 18px;
    height: 18px;
  }
  .emoji {
    font-size: 14px;
    font-weight: 400;
  }
  .small .emoji {
    font-size: 12px;
  }
  @media (forced-colors: active) {
    .pmark {
      border: 1px solid CanvasText;
    }
  }
</style>
