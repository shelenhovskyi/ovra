<script lang="ts">
// One request, inside its task: what the agent wants, word for word, with
// Deny and Allow, and "Always allow" with the request's own rule; never for a
// key, nor where it turns the project's saved answers on: those stay on the
// computer (ADR 0014, amendment 2026-12-07). The buttons wait ARM_MS after the
// request and the card appear, so the tap that opened the task cannot answer it.
import { onDestroy, type Snippet } from "svelte";
import { alwaysOffer, coversLine } from "../approvals/box";
import { describeTool, KEY_TOOL, verbAndObject } from "../approvals/describe";
import { ARM_MS } from "../approvals/queue.svelte";
import type { PermissionRequest } from "../lib/protocol";
import type { Phone } from "./phone.svelte";

let {
  phone,
  request,
  who,
  head,
  brief,
}: {
  phone: Phone;
  request: PermissionRequest;
  who?: string;
  /** A line above it: what kind of card and whose project, on Needs you. */
  head?: Snippet;
  /** Short, in a list: the title opens the request in full here, and its details wait there. */
  brief?: string;
} = $props();

const summary = $derived(describeTool(request.tool, request.input, request.call));
const what = $derived(verbAndObject(summary));
/** Details in words, not code: text, not mono (describe.ts names them). */
const PROSE = new Set(["description", "what happens", "shared branch", "not its own branch", "runs in CI"]);
/** The title says it already, whole: `ls -la` for a one-line command. */
const details = $derived(summary.details.filter((d) => !(what.object && d.text === what.object)));

const always = $derived.by(() => {
  const offer = request.tool === KEY_TOOL ? null : alwaysOffer(request, "");
  return offer && !offer.optIn ? offer : null;
});

let armed = $state(false);
let denying = $state(false);
let note = $state("");
const shownAt = Date.now();
let timer: ReturnType<typeof setTimeout> | undefined;

$effect(() => {
  const since = Math.max(phone.approvals.arrived.get(request.id) ?? shownAt, shownAt);
  armed = false;
  clearTimeout(timer);
  timer = setTimeout(() => (armed = true), Math.max(0, since + ARM_MS - Date.now()));
});
onDestroy(() => clearTimeout(timer));

function answer(decision: "allow" | "deny", forever = false): void {
  if (!armed) return;
  const why = decision === "deny" ? note.trim() || undefined : undefined;
  void phone.approvals.answer(request.id, decision, why, forever);
}
</script>

<article class="card" aria-labelledby="ask-{request.id}" data-testid="approval">
  {#if head}{@render head()}{/if}
  {#if who}<p class="fine">{who}</p>{/if}
  {#snippet title()}{what.verb}{#if what.object}{" "}<code>{what.object}</code>{/if}{/snippet}
  <h2 id="ask-{request.id}">{#if brief}<a href={brief}>{@render title()}</a>{:else}{@render title()}{/if}</h2>
  {#if request.reason}<p class="fine">{request.reason.text}</p>{/if}
  {#each brief ? [] : details as detail (detail.label)}
    {#if detail.label === "description"}
      <!-- The agent's own words on what it runs, under the title as on the computer. -->
      <p class="prose">{detail.text}</p>
    {:else}
      <section class="detail" aria-labelledby="ask-{request.id}-{detail.label}">
        <h3 id="ask-{request.id}-{detail.label}">{detail.label}</h3>
        {#if PROSE.has(detail.label)}<p class="prose">{detail.text}</p>{:else}<pre>{detail.text}</pre>{/if}
      </section>
    {/if}
  {/each}

  {#if phone.approvals.error}<p class="error" role="alert">{phone.approvals.error}</p>{/if}

  {#if denying}
    <form
      onsubmit={(e) => {
        e.preventDefault();
        answer("deny");
      }}
    >
      <label for="deny-{request.id}">Tell the agent why (optional)</label>
      <textarea id="deny-{request.id}" rows="3" bind:value={note}></textarea>
      <div class="actions">
        <button type="button" class="btn quiet" onclick={() => (denying = false)}>Cancel</button>
        <button type="submit" class="btn danger" aria-disabled={!armed}>Deny</button>
      </div>
    </form>
  {:else}
    <div class="actions">
      <button type="button" class="btn" aria-disabled={!armed} onclick={() => answer("deny")}>Deny</button>
      <button type="button" class="btn primary" aria-disabled={!armed} onclick={() => answer("allow")}>Allow</button>
    </div>
    {#if !brief}
      <div class="more">
        <button type="button" class="btn quiet sm" onclick={() => (denying = true)}>Deny and explain…</button>
        {#if always}
          <button
            type="button"
            class="btn quiet sm"
            title={always.note || undefined}
            aria-disabled={!armed}
            data-testid="always"
            onclick={() => answer("allow", true)}>Always allow</button
          >
        {/if}
      </div>
      {#if always && coversLine(always)}<p class="covers">{coversLine(always)}</p>{/if}
    {/if}
  {/if}
</article>

<style>
  /* The sheet of mobile.css's .card, edged in the colour of what waits. */
  .card {
    box-shadow:
      0 0 0 1px var(--warn),
      0 0 0 4px var(--warn-soft);
  }
  h2 {
    font: var(--t-title2);
    margin: 0;
    overflow-wrap: anywhere;
  }
  h2 a {
    color: inherit;
    text-decoration: none;
  }
  h2 code {
    font-family: var(--mono);
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
  }
  .prose {
    overflow-wrap: anywhere;
  }
  h3 {
    font: var(--t-caption);
    color: var(--text-2);
    margin: 0 0 var(--sp-1);
  }
  h3::first-letter {
    text-transform: uppercase;
  }
  pre {
    font: 400 0.875rem / 1.25rem var(--mono);
    background: var(--s3);
    padding: var(--sp-3);
    border-radius: var(--r-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 40vh;
    overflow: auto;
    margin: 0;
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: var(--sp-3);
  }
  /* One line on a phone: the hint is small print beside the quiet answer. */
  .more {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0 var(--sp-2);
    margin-top: calc(-1 * var(--sp-1));
  }
  /* What Always allow covers: small print that wraps, so a long name never widens the button. */
  .covers {
    margin: 0;
    font: var(--t-small);
    color: var(--text-3);
    overflow-wrap: anywhere;
  }
  form {
    display: grid;
    gap: var(--sp-2);
  }
  label {
    font: var(--t-headline);
  }
  .error {
    color: var(--danger);
  }
</style>
