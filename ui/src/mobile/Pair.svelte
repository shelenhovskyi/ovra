<script lang="ts">
import { guessName, type Identity } from "./identity";
import { type PairStep, pair } from "./pair";

let {
  origin,
  secret,
  post,
  onPaired,
  homeScreenFirst = false,
}: {
  origin: string;
  secret: string;
  post: typeof fetch;
  onPaired: (identity: Identity) => void;
  /** Safari on an iPhone: notifications need the Home Screen app, which pairs on its own. */
  homeScreenFirst?: boolean;
} = $props();

let name = $state(guessName(navigator.userAgent));
let step = $state<PairStep | null>(null);
let busy = $state(false);
let copied = $state<"no" | "yes" | "failed">("no");

async function copyLink(): Promise<void> {
  try {
    await navigator.clipboard.writeText(`${origin}/#pair=${secret}`);
    copied = "yes";
  } catch {
    copied = "failed";
  }
}

async function start(event: SubmitEvent): Promise<void> {
  event.preventDefault();
  if (busy) return;
  busy = true;
  await pair(
    origin,
    secret,
    name.trim() || "Phone",
    (next) => {
      step = next;
      if (next.kind === "paired") onPaired(next.identity);
    },
    post,
  );
  busy = false;
}
</script>

<section aria-labelledby="pair-title">
  <h1 id="pair-title">Pair with Ovra</h1>
  {#if step?.kind === "waiting"}
    <p>Check that your computer shows the same code, then click Allow there.</p>
    <p class="code" data-testid="pair-code" aria-label="Code {step.code.split('').join(' ')}">{step.code}</p>
    <p role="status">Waiting for your computer…</p>
  {:else if step?.kind === "failed"}
    <p role="alert">{step.message}</p>
  {:else}
    <p>This phone can see your tasks, answer their requests, reply and stop them.</p>
    {#if homeScreenFirst}
      <div class="first" data-testid="home-screen-first">
        <p>
          For notifications, open Ovra from the Home Screen: copy this link, tap Share, then Add to Home Screen, open
          Ovra there and paste the link. The link works for 5 minutes.
        </p>
        <button type="button" class="btn" onclick={() => void copyLink()}>Copy link</button>
        {#if copied === "yes"}<p role="status">Copied.</p>{/if}
        {#if copied === "failed"}<p role="alert">Could not copy. In the camera, press and hold the code's link and choose Copy.</p>{/if}
        <p>Or pair here, without notifications:</p>
      </div>
    {/if}
    <form onsubmit={start}>
      <label for="phone-name">Name of this phone</label>
      <input id="phone-name" type="text" bind:value={name} maxlength="40" autocomplete="off" />
      <button type="submit" class="btn primary" aria-disabled={busy}>Pair</button>
    </form>
  {/if}
</section>

<style>
  h1 {
    font: var(--t-title1);
  }
  p {
    color: var(--text-2);
  }
  form {
    display: grid;
    gap: var(--sp-3);
  }
  label {
    font: var(--t-headline);
  }
  form,
  .first {
    background: var(--s1);
    box-shadow: var(--island-ring);
    border-radius: var(--r-lg);
    padding: var(--sp-4);
  }
  .first p {
    margin: 0;
  }
  .first {
    display: grid;
    gap: var(--sp-2);
    margin-bottom: var(--sp-4);
  }
  .code {
    font: 600 44px / 52px var(--mono);
    letter-spacing: 0.2em;
    color: var(--text);
    text-align: center;
    margin: var(--sp-6) 0;
  }
</style>
