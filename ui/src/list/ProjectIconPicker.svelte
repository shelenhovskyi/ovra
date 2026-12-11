<script lang="ts">
// "Icon and colour…" from a block's More menu (docs/specs/project-icons.md):
// the project's own icon when one was found, the task-kind symbols, the eight
// hues, an emoji, a picture of one's own, or the letters. A press applies at
// once; a second choice replaces it, so nothing asks first.
import { untrack } from "svelte";
import Popover from "../kit/Popover.svelte";
import type { Project, TaskKind } from "../lib/protocol";
import { HUES, openProjects } from "../shell/open-projects.svelte";
import ProjectMark from "../shell/ProjectMark.svelte";
import { type IconChoice, projectIcons, shrink } from "../shell/project-icon.svelte";
import KindIcon from "./KindIcon.svelte";
import { KINDS } from "./kinds";

let {
  top,
  left,
  project,
  onclose,
}: {
  /** Where it opens, in window pixels: under the block's head, at its start. */
  top: number;
  left: number;
  project: Project;
  onclose: () => void;
} = $props();

const icons = projectIcons();
const blocks = openProjects();
const SYMBOLS = Object.keys(KINDS) as TaskKind[];
const choice = $derived(icons.choice(project.id));
const found = $derived(icons.found(project.id));
const hue = $derived(blocks.hue(project.id));
/** The emoji field starts with the one in use. */
let emoji = $state(untrack(() => (choice?.kind === "emoji" ? choice.text : "")));
let file: HTMLInputElement;

function choose(next: IconChoice | null): void {
  icons.choose(project.id, next);
}

/** The first character the person typed (one emoji, flags and skin tones included). */
function typed(text: string): void {
  const first = [...new Intl.Segmenter().segment(text.trim())][0]?.segment;
  emoji = first ?? "";
  if (first) choose({ kind: "emoji", text: first });
}

async function picked(): Promise<void> {
  const picture = file.files?.[0];
  if (!picture) return;
  const src = await new Promise<string>((done, fail) => {
    const reader = new FileReader();
    reader.onload = () => done(String(reader.result));
    reader.onerror = () => fail(reader.error);
    reader.readAsDataURL(picture);
  });
  choose({ kind: "image", src: await shrink(src) });
  file.value = "";
}
</script>

<div class="place" style:top="{top}px" style:left="{left}px">
  <Popover label="Icon and colour" {onclose}>
    <div class="body">
      <div class="now"><ProjectMark {project} /><span class="name">{project.name}</span></div>
      {#if found}
        <button type="button" class="line" aria-pressed={!choice} onclick={() => choose(null)}>
          <img src={found} alt="" />From the project
        </button>
      {/if}
      <div class="grid" role="group" aria-label="Symbols">
        {#each SYMBOLS as symbol (symbol)}
          <button
            type="button"
            class="pick"
            aria-label={KINDS[symbol].name}
            title={KINDS[symbol].name}
            aria-pressed={choice?.kind === "symbol" && choice.symbol === symbol}
            onclick={() => choose({ kind: "symbol", symbol })}><KindIcon kind={symbol} state="done" /></button
          >
        {/each}
      </div>
      <div class="hues" role="group" aria-label="Colour">
        {#each HUES as h, at (h)}
          <button
            type="button"
            class="hue"
            style:--hue={h}
            aria-label="Colour {at + 1}"
            aria-pressed={h === hue}
            onclick={() => blocks.setHue(project.id, h)}
          ></button>
        {/each}
      </div>
      <label class="line">
        <span>Emoji</span>
        <input class="emoji" value={emoji} maxlength="16" oninput={(e) => typed(e.currentTarget.value)} />
      </label>
      <button type="button" class="line" onclick={() => file.click()}>Choose an image…</button>
      <input bind:this={file} type="file" accept="image/*" hidden onchange={() => void picked()} />
      <button type="button" class="line" aria-pressed={choice?.kind === "letters" || (!choice && !found)} onclick={() => choose({ kind: "letters" })}
        >Letters</button
      >
    </div>
  </Popover>
</div>

<style>
  .place {
    position: fixed;
    z-index: 20;
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    width: calc(8 * 32px + 7 * var(--sp-1));
  }
  .now {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    font: var(--t-headline);
  }
  .name {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(8, 32px);
    gap: var(--sp-1);
  }
  .pick {
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    padding: 0;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
    --mark-ground: transparent;
  }
  .pick :global(.kind) {
    --c: var(--text-2);
  }
  .pick:hover,
  .line:hover {
    background: var(--hover);
  }
  .pick:hover :global(.kind),
  .pick[aria-pressed="true"] :global(.kind) {
    --c: var(--text);
  }
  .pick[aria-pressed="true"],
  .line[aria-pressed="true"] {
    background: var(--sel);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .hues {
    display: flex;
    gap: var(--sp-2);
    padding: 0 var(--sp-1);
  }
  .hue {
    width: 22px;
    height: 22px;
    padding: 0;
    background: oklch(0.7 0.13 var(--hue));
    border: 0;
    border-radius: 50%;
    cursor: pointer;
  }
  .hue[aria-pressed="true"] {
    box-shadow:
      0 0 0 2px var(--s4),
      0 0 0 4px var(--text-2);
  }
  .line {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    justify-content: space-between;
    min-height: var(--row);
    padding: 0 var(--sp-2);
    color: var(--text);
    font: var(--t-small);
    text-align: start;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
    cursor: pointer;
  }
  button.line {
    justify-content: flex-start;
  }
  .line img {
    width: 18px;
    height: 18px;
    border-radius: var(--r-xs);
  }
  .emoji {
    width: 48px;
    height: 28px;
    font-size: 16px;
    text-align: center;
    background: var(--s3);
    border: 1px solid var(--ctl-edge);
    border-radius: var(--r-sm);
  }
  @media (forced-colors: active) {
    .hue {
      border: 1px solid CanvasText;
    }
    .hue[aria-pressed="true"] {
      outline: 2px solid Highlight;
    }
  }
</style>
