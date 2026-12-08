<script lang="ts">
// An extension's settings form on its page (level 3, docs/specs/extensions.md):
// text, number, switch and choice fields as its manifest names them, each kept
// by the core (`ext.set_setting`), which refuses a value that does not fit.
// The page reads the rows again once a value is kept.
import type { ExtSetting } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { sentence } from "./said";

const { id, fields }: { id: string; fields: ExtSetting[] } = $props();
const { transport } = useOvra();

/** Why the last value of a field was not kept, by key. */
let refused = $state<Record<string, string>>({});

async function save(field: ExtSetting, value: string | number | boolean, input?: HTMLInputElement): Promise<void> {
  const { [field.key]: _was, ...rest } = refused;
  refused = rest;
  try {
    await transport.call({ method: "ext.set_setting", params: { id, key: field.key, value } });
  } catch (err) {
    const why = err instanceof CoreError ? err.error.message : String(err);
    refused = { ...refused, [field.key]: sentence(why) };
    if (input) input.value = field.value === null ? "" : String(field.value);
  }
}

/** A number as typed; an empty or unreadable field puts the kept value back. */
function saveNumber(field: ExtSetting, input: HTMLInputElement): void {
  const value = input.valueAsNumber;
  if (Number.isFinite(value)) void save(field, value, input);
  else input.value = field.value === null ? "" : String(field.value);
}
</script>

{#each fields as field (field.key)}
  {@const at = `ext-setting-${field.key}`}
  <div class="xrow" data-setting={field.key}>
    <label class="text" for={at}>{field.title}</label>
    {#if field.type === "switch"}
      <input
        id={at}
        type="checkbox"
        role="switch"
        checked={field.value === true}
        onchange={(e) => void save(field, e.currentTarget.checked)}
      />
    {:else if field.type === "choice"}
      <select id={at} value={field.value ?? ""} onchange={(e) => void save(field, e.currentTarget.value)}>
        {#if field.value === null}<option value="" disabled></option>{/if}
        {#each field.choices ?? [] as choice (choice)}<option value={choice}>{choice}</option>{/each}
      </select>
    {:else if field.type === "number"}
      <input
        id={at}
        type="number"
        value={field.value ?? ""}
        onchange={(e) => saveNumber(field, e.currentTarget)}
      />
    {:else}
      <input
        id={at}
        type="text"
        spellcheck="false" autocorrect="off"
        value={field.value ?? ""}
        onchange={(e) => void save(field, e.currentTarget.value, e.currentTarget)}
      />
    {/if}
    {#if refused[field.key]}<p class="error" role="alert">{refused[field.key]}</p>{/if}
  </div>
{/each}

<style>
  input[type="text"],
  input[type="number"],
  select {
    box-sizing: border-box;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  input[type="text"] {
    width: 220px;
  }
  input[type="number"] {
    width: 100px;
  }
</style>
