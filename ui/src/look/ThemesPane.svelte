<script lang="ts">
// Settings > General > Themes: the chosen theme, every token of it. The
// whole window is the preview: each change shows at once. A built-in theme
// is never changed: the first edit makes the person's own copy of it.
// Readability is checked as colours change; Fix moves only what fails.
import { useOvra } from "../shell/context";
import AgentTheme from "./AgentTheme.svelte";
import { checkTheme, fixTheme } from "./checks";
import { parse, toHex } from "./colour";
import { readTheme, themeFileName, writeTheme } from "./file";
import { look, newId } from "./look.svelte";
import { builtIn, type Density, EDITABLE, RADIUS_RANGE, resolve, type Scheme, TEXT_RANGE, type Theme } from "./themes";

const { workspace } = useOvra();

const theme = $derived(look.chosen);
const own = $derived(!builtIn(theme.id));
/** The scheme whose colours the pickers edit; the window shows it while this pane is open. */
let scheme = $state<Scheme>(look.scheme);
$effect(() => {
  look.showScheme = scheme === (look.appearance === "system" ? look.system : look.appearance) ? null : scheme;
});
$effect(() => () => (look.showScheme = null));

const colours = $derived(resolve(theme, scheme));
const problems = $derived(checkTheme(theme));
let note = $state<string | null>(null);
let removed = $state<Theme | null>(null);

/** The person's own theme to change: the chosen one, or a new copy of a built-in one. */
function mine(): Theme {
  if (own) return theme;
  const copy: Theme = {
    ...theme,
    id: newId(),
    name: `${theme.name} (mine)`,
    dark: {},
    light: {},
    ...(theme.id === "paper" ? {} : { base: theme.id }),
  };
  const kept = look.keep(copy);
  look.choose(kept.id);
  return kept;
}

function change(patch: Partial<Theme>): void {
  // Editing shows the theme being edited, not an agent's draft.
  look.preview = null;
  removed = null;
  note = null;
  look.keep({ ...mine(), ...patch });
}

function setColour(token: string, value: string): void {
  const t = mine();
  change({ [scheme]: { ...t[scheme], [token]: value } });
}

function fix(): void {
  const before = problems.length;
  look.keep(fixTheme(mine()));
  const left = checkTheme(look.chosen).length;
  note = left ? `${before - left} fixed; ${left} could not be fixed by moving lightness.` : null;
}

function remove(): void {
  removed = theme;
  look.remove(theme.id);
}

function undoRemove(): void {
  if (!removed) return;
  look.keep(removed);
  look.choose(removed.id);
  removed = null;
}

let picker = $state<HTMLInputElement>();
async function importFile(file: File | undefined): Promise<void> {
  if (!file) return;
  const read = readTheme(await file.text());
  if (!read.ok) {
    note = read.why;
    return;
  }
  const kept = look.keep({ ...read.theme, id: newId() });
  look.choose(kept.id);
  note = null;
}

function exportFile(): void {
  const url = URL.createObjectURL(new Blob([writeTheme(theme)], { type: "application/json" }));
  const a = document.createElement("a");
  a.href = url;
  a.download = themeFileName(theme);
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

let copied = $state(false);
/** The theme file's text on the clipboard: where a download cannot be saved, it can be pasted into a file. */
async function copy(): Promise<void> {
  try {
    await navigator.clipboard.writeText(writeTheme(theme));
    copied = true;
    setTimeout(() => (copied = false), 1500);
  } catch {
    note = "The clipboard refused the theme.";
  }
}

const hex = (value: string | undefined) => {
  try {
    return toHex(parse(value));
  } catch {
    return "#000000";
  }
};
const FONTS: [string, string][] = [
  ["system", "System"],
  ["serif", "Serif"],
  ["rounded", "Rounded"],
  ["mono", "Monospace"],
];
const DENSITIES: [Density, string][] = [
  ["compact", "Compact"],
  ["regular", "Regular"],
  ["roomy", "Roomy"],
];
</script>

{#if workspace.project}
  {#key workspace.project.id}<AgentTheme project={workspace.project.id} />{/key}
{/if}

<section class="group" aria-labelledby="theme-name">
  <div class="head">
    <h3 id="theme-name">{theme.name}</h3>
    <div class="seg" role="radiogroup" aria-label="Colours of" data-testid="edit-scheme">
      <button type="button" role="radio" aria-checked={scheme === "light"} onclick={() => (scheme = "light")}>Light</button>
      <button type="button" role="radio" aria-checked={scheme === "dark"} onclick={() => (scheme = "dark")}>Dark</button>
    </div>
  </div>

  {#if problems.length}
    <div class="warn" role="status" data-testid="theme-problems">
      <p>
        {problems.length === 1 ? "1 colour is" : `${problems.length} colours are`} hard to read or to tell apart.
        <button type="button" class="btn sm" onclick={fix} data-testid="fix-theme">Fix</button>
      </p>
      <ul>
        {#each problems.slice(0, 4) as p, i (i)}
          <li>{p.scheme === "dark" ? "Dark" : "Light"}: {p.what}, {p.how}</li>
        {/each}
      </ul>
    </div>
  {/if}
  {#if note}<p class="note" role="status">{note}</p>{/if}

  <div class="box">
    {#if own}
      <label class="field">
        <span>Name</span>
        <input value={theme.name} maxlength="60" onchange={(e) => change({ name: e.currentTarget.value.trim() || theme.name })} data-testid="theme-name" />
      </label>
    {/if}
    <label class="field">
      <span>Corners</span>
      <input
        type="range"
        min={RADIUS_RANGE[0]}
        max={RADIUS_RANGE[1]}
        value={theme.radius ?? 6}
        oninput={(e) => change({ radius: Number(e.currentTarget.value) })}
        data-testid="theme-radius"
      />
      <output>{theme.radius ?? 6} px</output>
    </label>
    <div class="field">
      <span id="theme-density">Spacing</span>
      <div class="seg" role="radiogroup" aria-labelledby="theme-density">
        {#each DENSITIES as [value, label] (value)}
          <button type="button" role="radio" aria-checked={(theme.density ?? "regular") === value} onclick={() => change({ density: value })}
            >{label}</button
          >
        {/each}
      </div>
    </div>
    <label class="field">
      <span>Font</span>
      <select
        value={FONTS.some(([f]) => f === (theme.font ?? "system")) ? (theme.font ?? "system") : "other"}
        onchange={(e) => change({ font: e.currentTarget.value === "other" ? "Inter" : e.currentTarget.value })}
        data-testid="theme-font"
      >
        {#each FONTS as [value, label] (value)}<option {value}>{label}</option>{/each}
        <option value="other">Other installed font…</option>
      </select>
      {#if theme.font && !FONTS.some(([f]) => f === theme.font)}
        <input value={theme.font} aria-label="Font name" onchange={(e) => change({ font: e.currentTarget.value })} />
      {/if}
    </label>
    <label class="field">
      <span>Code font</span>
      <input
        value={theme.codeFont ?? ""}
        placeholder="System"
        onchange={(e) => change({ codeFont: e.currentTarget.value.trim() || undefined })}
        data-testid="theme-code-font"
      />
    </label>
    <label class="field">
      <span>Text size</span>
      <input
        type="range"
        min={TEXT_RANGE[0]}
        max={TEXT_RANGE[1]}
        step="1"
        value={theme.textSize ?? 100}
        onchange={(e) => change({ textSize: Number(e.currentTarget.value) })}
        data-testid="theme-text-size"
      />
      <output>{theme.textSize ?? 100} %</output>
    </label>
  </div>

  {#each EDITABLE as group (group.group)}
    <h4>{group.group}</h4>
    <div class="colours">
      {#each group.tokens as [token, label] (token)}
        <label class="colour">
          <input
            type="color"
            value={hex(colours[token])}
            oninput={(e) => setColour(token, e.currentTarget.value)}
            data-testid={`colour-${token}`}
          />
          <span>{label}</span>
        </label>
      {/each}
    </div>
  {/each}

  <div class="actions">
    <button type="button" class="btn sm" onclick={() => picker?.click()} data-testid="import-theme">Import…</button>
    <button type="button" class="btn sm" onclick={exportFile} data-testid="export-theme">Export</button>
    <button type="button" class="btn sm" onclick={() => void copy()} data-testid="copy-theme">{copied ? "Copied" : "Copy"}</button>
    {#if own}
      <button type="button" class="btn sm" onclick={remove} data-testid="delete-theme">Delete</button>
    {/if}
    <input
      bind:this={picker}
      type="file"
      accept=".json,application/json"
      hidden
      onchange={(e) => void importFile(e.currentTarget.files?.[0])}
    />
  </div>
  {#if removed}
    <p class="note" role="status">
      {removed.name} deleted. <button type="button" class="link" onclick={undoRemove}>Undo</button>
    </p>
  {/if}
</section>

<style>
  .group + :global(.group),
  :global(.group) + .group {
    margin-top: var(--sp-5);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    margin-bottom: var(--sp-2);
  }
  h3,
  h4 {
    margin: 0;
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  h4 {
    margin: var(--sp-4) 0 var(--sp-2);
  }
  .field {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
  }
  .field + .field {
    margin-top: var(--sp-3);
  }
  .field > span {
    flex: none;
    min-width: 160px;
    color: var(--text-2);
  }
  .field input:not([type="range"]),
  .field select {
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  output {
    min-width: 48px;
    color: var(--text-2);
    font-variant-numeric: tabular-nums;
  }
  .colours {
    padding: var(--sp-3) var(--sp-4);
    background: var(--s2);
    border-radius: var(--r-md);
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: var(--sp-2) var(--sp-4);
  }
  .colour {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
  }
  .colour input {
    flex: none;
    width: var(--ctl-sm);
    height: var(--ctl-sm);
    padding: 0;
    background: none;
    border: 0;
    border-radius: var(--r-xs);
    box-shadow: none;
  }
  .warn {
    margin-bottom: var(--sp-3);
    padding: var(--sp-3) var(--sp-4);
    color: var(--text);
    background: var(--warn-soft);
    border-radius: var(--r-md);
  }
  .warn p {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    margin: 0;
  }
  .warn ul {
    margin: var(--sp-2) 0 0;
    padding-left: var(--sp-5);
    color: var(--text-2);
  }
  .note {
    margin: 0 0 var(--sp-3);
    color: var(--text-2);
  }
  .actions {
    display: flex;
    gap: var(--btn-gap);
    margin-top: var(--sp-4);
  }
  .link {
    padding: 0;
    color: var(--accent);
    background: none;
    border: 0;
  }
</style>
