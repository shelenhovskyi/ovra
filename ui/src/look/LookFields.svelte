<script lang="ts">
// Settings > General > Look: light or dark (the system's or chosen) and the
// theme, each shown as a small picture of the window in its own colours.
// Editing a theme and making one with an agent live under Themes.
import { type Appearance, look } from "./look.svelte";
import { resolve, type Theme } from "./themes";

const { onedit }: { onedit: () => void } = $props();

const APPEARANCES: [Appearance, string][] = [
  ["system", "System"],
  ["light", "Light"],
  ["dark", "Dark"],
];

/** A swatch's colours, as custom properties of its own. */
function swatch(theme: Theme): string {
  const c = resolve(theme, look.scheme);
  return `--w-page:${c.page};--w-s1:${c.s1};--w-text:${c.text};--w-text-2:${c["text-2"]};--w-accent:${c.accent};--w-r:${Math.min(theme.radius ?? 8, 10)}px`;
}
</script>

<div class="field">
  <span id="look-appearance">Appearance</span>
  <div class="seg" role="radiogroup" aria-labelledby="look-appearance" data-testid="appearance">
    {#each APPEARANCES as [value, label] (value)}
      <button type="button" role="radio" aria-checked={look.appearance === value} onclick={() => look.setAppearance(value)}
        >{label}</button
      >
    {/each}
  </div>
</div>
<div class="field top">
  <span id="look-theme">Theme</span>
  <div class="themes" role="radiogroup" aria-labelledby="look-theme" data-testid="themes">
    {#each look.all as theme (theme.id)}
      <button
        type="button"
        role="radio"
        class="theme"
        aria-checked={look.themeId === theme.id && !look.preview}
        onclick={() => look.choose(theme.id)}
        data-testid={`theme-${theme.id}`}
      >
        <span class="pic" style={swatch(theme)} aria-hidden="true">
          <span class="sheet"><span class="line"></span><span class="line short"></span><span class="dot"></span></span>
        </span>
        <span class="name">{theme.name}</span>
      </button>
    {/each}
    <button type="button" class="btn sm edit" onclick={onedit} data-testid="edit-theme">Edit…</button>
  </div>
</div>

<style>
  .field {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
  .field + .field {
    margin-top: var(--sp-3);
  }
  .field.top {
    align-items: flex-start;
  }
  .field > span {
    flex: none;
    min-width: 160px;
    color: var(--text-2);
  }
  .themes {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--sp-2);
  }
  .theme {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    align-items: center;
    padding: var(--sp-1);
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-md);
  }
  .theme:hover {
    color: var(--text);
  }
  .theme[aria-checked="true"] {
    color: var(--text);
  }
  .theme[aria-checked="true"] .pic {
    box-shadow:
      0 0 0 2px var(--s1),
      0 0 0 4px var(--accent);
  }
  .pic {
    display: block;
    width: 76px;
    height: 52px;
    padding: var(--sp-2) 0 0 var(--sp-3);
    background: var(--w-page);
    border-radius: var(--r-sm);
    box-shadow: inset 0 0 0 1px var(--ctl-edge);
  }
  .sheet {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    height: 100%;
    padding: var(--sp-2);
    background: var(--w-s1);
    border-radius: var(--w-r) 0 0 0;
  }
  .line {
    width: 34px;
    height: 4px;
    background: var(--w-text);
    border-radius: 2px;
  }
  .line.short {
    width: 22px;
    background: var(--w-text-2);
  }
  .dot {
    position: absolute;
    right: 8px;
    bottom: 8px;
    width: 18px;
    height: 8px;
    background: var(--w-accent);
    border-radius: 4px;
  }
  .name {
    font: var(--t-small);
  }
  .edit {
    align-self: center;
    margin-left: var(--sp-1);
  }
</style>
