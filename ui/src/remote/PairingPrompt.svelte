<script lang="ts">
// Asks the person, wherever they are in Ovra, whether the phone that used the
// pairing code may connect; and, while phone access is on, says so in the
// footer. Deny has the focus: allowing takes a deliberate choice. A scrim
// dims the window under it (over Settings too, where pairing starts) and
// takes no answer: only Deny or Allow does.
import { tick, untrack } from "svelte";
import { openSettings } from "../settings/commands";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { PhoneAccess } from "./phone.svelte";

const { transport } = useOvra();
const phone = new PhoneAccess(transport);

$effect(() => untrack(() => phone.follow()));

let deny = $state<HTMLButtonElement>();
let allow = $state<HTMLButtonElement>();

/** Tab stays on the two answers: the window under the scrim waits. */
function onkeydown(event: KeyboardEvent): void {
  if (event.code !== "Tab") return;
  event.preventDefault();
  (document.activeElement === deny ? allow : deny)?.focus();
}
$effect(() => {
  if (!phone.request) return;
  void tick().then(() => deny?.focus());
});

const connected = $derived(phone.status?.connected ?? 0);
</script>

{#if phone.status?.enabled}
  <button type="button" class="indicator" onclick={() => openSettings("phone")} data-testid="phone-indicator"
    ><Icon name="phone" small /><span class="word"
      >{connected === 0 ? "Phone access on" : connected === 1 ? "1 phone connected" : `${connected} phones connected`}</span
    ></button
  >
{/if}
{#if phone.request}
  <div class="scrim" data-testid="pairing-scrim"></div>
  <div class="prompt" role="alertdialog" aria-modal="true" aria-labelledby="pair-title" aria-describedby="pair-line pair-warn"
    data-testid="pairing-prompt"
    tabindex="-1"
    {onkeydown}
  >
    <h2 id="pair-title">Let “{phone.request.name}” connect?</h2>
    <p id="pair-line">Your phone should show the same code:</p>
    <p class="code" data-testid="pairing-code">{phone.request.code}</p>
    <p id="pair-warn" class="warn">Allow only if your phone shows this code now.</p>
    <p class="hint">It will see your agents, answer their requests, send them messages and stop them.</p>
    <div class="actions">
      <button class="btn" type="button" bind:this={deny} onclick={() => void phone.answer(false)}>Deny</button>
      <button type="button" class="btn primary" bind:this={allow} onclick={() => void phone.answer(true)}>Allow</button>
    </div>
  </div>
{/if}

<style>
  .indicator {
    height: 100%;
    padding: 0 var(--sp-2);
    font: var(--t-caption);
    color: var(--text-2);
    background: transparent;
    border: 0;
    cursor: default;
  }
  /* In the top bar: the words while there is room; folded to the phone's icon in a narrow bar (TopBar). */
  .indicator {
    display: inline-flex;
    align-items: center;
    white-space: nowrap;
  }
  .indicator > :global(svg) {
    display: none;
  }
  .indicator:hover {
    color: var(--text);
  }
  /* The scrim and the prompt sit above Settings (90, 91), where pairing
     usually starts, and under the approvals banner (1000). */
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 119;
    background: var(--scrim);
    animation: fade var(--dur-2) var(--ease-out);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  .prompt {
    position: fixed;
    top: 20%;
    left: 50%;
    z-index: 120;
    width: min(360px, calc(100vw - 32px));
    padding: var(--sp-4);
    transform: translateX(-50%);
    background: var(--s1);
    border-radius: var(--r-lg);
    box-shadow: var(--shadow);
  }
  h2 {
    margin: 0 0 var(--sp-2);
    font: var(--t-title3);
    font-weight: 600;
  }
  p {
    margin: 0 0 var(--sp-2);
  }
  .code {
    font-size: 32px;
    font-variant-numeric: tabular-nums;
    letter-spacing: 0.2em;
    text-align: center;
  }
  .warn {
    font-weight: 600;
  }
  .hint {
    font: var(--t-small);
    color: var(--text-2);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--sp-2);
  }
  @media (forced-colors: active) {
    .prompt {
      border: 1px solid CanvasText;
    }
  }
</style>
