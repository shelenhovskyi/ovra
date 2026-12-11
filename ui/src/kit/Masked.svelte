<script lang="ts">
// Text an agent's step showed (a command, its output) with keys and access
// codes as dots until pressed (`secrets.ts`; the press is `toggleSecrets`).
// `inControl`: the text sits in a link, button or fold's line, so a hidden
// value is no control of its own there.
import { HIDDEN, SHOW, secretParts } from "./secrets";

let { text, inControl = false }: { text: string; inControl?: boolean } = $props();

const parts = $derived(secretParts(text));
</script>

<!-- One line: whitespace here would show inside a <pre>. Keyed by the value, so a new one never arrives shown. -->
{#each parts as part, n (`${n}:${part.text}`)}{#if !part.secret}{part.text}{:else if inControl}<span class="secret" title={SHOW} aria-label={HIDDEN}>{part.text}</span>{:else}<span class="secret" role="button" tabindex="0" title={SHOW} aria-label={HIDDEN} aria-pressed="false">{part.text}</span>{/if}{/each}
