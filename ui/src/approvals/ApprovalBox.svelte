<script lang="ts" module>
import { registerContextKeys } from "../keys/context-keys";

// The box's own keys, for Settings > Keyboard; the box handles them itself.
registerContextKeys(
  [
    { keys: "Mod+Enter", title: "Allow once" },
    { keys: "Mod+Backspace", title: "Deny" },
  ].map((key) => ({ ...key, where: "Approval box (while it has focus)" })),
);
</script>

<script lang="ts">
// One permission request on the board (docs/specs/redesign-board.md, N2a):
// what the agent wants, the thing itself in mono, the agent's own words as
// its claim, why it asks; Deny, then Allow once (a key: for this task; a site: Allow). The box keeps its height
// after the answer: a result line takes the buttons' place and the focus,
// so a second click lands on text (ROUND-3 rule 1). Cmd/Ctrl+Enter and
// Cmd/Ctrl+Backspace act only while the focus is inside the box and not in
// a text field (rule 2). Nothing here answers on its own.
import { formatShortcut, isApple, matchesShortcut, parseShortcut } from "../keys/shortcut";
import Cut from "../kit/Cut.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import type { Decision } from "../lib/protocol";
import { siteKey, toolKey } from "../needs/queue";
import { useOvra } from "../shell/context";
import { allowLabel, type Asked, boxText, identical, resultText } from "./box";
import { ARM_MS, approvalQueue } from "./queue.svelte";

let {
  asked,
  where = "",
  compact = false,
  onanswer,
}: {
  asked: Asked;
  /** The folder or repository it works in: "in its copy of spark-api". */
  where?: string;
  /** Inside the Needs you list: no key hints, the agent's words may wrap. */
  compact?: boolean;
  /** After the core took the answer. */
  onanswer?: (decision: Decision) => void;
} = $props();

const { transport } = useOvra();
const queue = approvalQueue(transport);
const browsers = sessionBrowsers(transport);
const apple = isApple();
const ALLOW = parseShortcut("Mod+Enter", apple);
const DENY = parseShortcut("Mod+Backspace", apple);

const text = $derived(boxText(asked));
const key = $derived(asked.kind === "tool" ? toolKey(asked.request.id) : siteKey(asked.ask));
let sending = $state(false);
let answered = $state<Decision | null>(null);
let failed = $state<string | null>(null);
/** A press or key this soon after the box appeared is not meant for it. */
let armed = $state(false);

$effect(() => {
  const wait = setTimeout(() => (armed = true), ARM_MS);
  return () => clearTimeout(wait);
});

/** Answered somewhere else (the phone, another window) or its session ended. */
const waits = $derived(
  asked.kind === "tool"
    ? queue.pending.some((r) => r.id === asked.request.id)
    : browsers.asks.some((a) => siteKey(a) === siteKey(asked.ask)),
);
const gone = $derived(answered === null && !sending && !waits);
/** "× 3": the same call asked three times, answered one at a time. */
const same = $derived(asked.kind === "tool" && waits ? identical(queue.pending, asked.request) : 0);

/** Sends the answer; true once the core took it. */
async function send(decision: Decision): Promise<boolean> {
  if (asked.kind === "tool") {
    if (await queue.answer(asked.request.id, decision)) return true;
    failed = queue.error;
    return false;
  }
  try {
    await browsers.answer(asked.ask, decision === "allow");
    return true;
  } catch (err) {
    failed = `Could not send the answer: ${err instanceof Error ? err.message : String(err)}`;
    return false;
  }
}

async function answer(decision: Decision): Promise<void> {
  if (!armed || answered !== null || sending || gone) return;
  failed = null;
  sending = true;
  const sent = await send(decision);
  sending = false;
  if (sent) {
    answered = decision;
    onanswer?.(decision);
  }
}

function inField(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)
  );
}

function keydown(event: KeyboardEvent): void {
  if (event.defaultPrevented || inField(event.target)) return;
  const decision = ALLOW && matchesShortcut(event, ALLOW) ? "allow" : DENY && matchesShortcut(event, DENY) ? "deny" : null;
  if (!decision) return;
  event.preventDefault();
  void answer(decision);
}
</script>

<!-- The keys belong to the box only while focus is inside it (ROUND-3 rule 2). -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<section
  class="box"
  class:compact
  data-testid="approval-box"
  data-need={key}
  tabindex="-1"
  aria-label="Approval: {text.head}"
  onkeydown={keydown}
>
  <div class="top">
    <span class="head" class:waits={answered === null && !gone}>{answered === null && !gone ? text.head : text.past}</span>
    {#if same > 1}<span class="where" title="{same} identical requests, answered one at a time">× {same}</span>{/if}
    {#if where}<span class="where"><Cut text="in {where}" /></span>{/if}
  </div>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre class="code" tabindex="0" aria-label="What it wants to do">{text.code}</pre>
  {#if text.says}
    <p class="line" class:wrap={compact}>{#if compact}The agent says: {text.says}{:else}<Cut text="The agent says: {text.says}" />{/if}</p>
  {/if}
  <p class="line slot" class:error={failed !== null}>
    {#if failed}{failed}{:else if text.why}<Cut text="Why it asks: {text.why}" />{/if}
  </p>
  <div class="acts">
    {#if answered}
      <ResultLine text={resultText(answered, asked)} />
    {:else if gone}
      <p class="line" role="status">No longer waits: it was answered elsewhere.</p>
    {:else}
      <span class="grow"></span>
      <button
        type="button"
        class="btn"
        aria-disabled={!armed}
        aria-keyshortcuts={apple ? "Meta+Backspace" : "Control+Backspace"}
        title="Deny ({formatShortcut('Mod+Backspace', apple)}, while this box has focus)"
        onclick={() => void answer("deny")}>Deny</button
      >
      <button
        type="button"
        class="btn primary"
        aria-disabled={!armed}
        aria-keyshortcuts={apple ? "Meta+Enter" : "Control+Enter"}
        title="{allowLabel(asked)} ({formatShortcut('Mod+Enter', apple)}, while this box has focus)"
        onclick={() => void answer("allow")}
        >{allowLabel(asked)}{#if !compact}<kbd>{formatShortcut("Mod+Enter", apple)}</kbd>{/if}</button
      >
    {/if}
  </div>
</section>

<style>
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-3);
    min-width: 0;
    padding: var(--pad-panel);
    border-radius: var(--r-sm);
    background: var(--s2);
    box-shadow: inset 0 0 0 1px var(--separator);
  }
  .box.compact {
    background: var(--s1);
  }
  .box:focus {
    outline: 0;
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    min-width: 0;
  }
  .head {
    flex: none;
    font-weight: 600;
  }
  .head.waits {
    color: var(--waits);
  }
  .where {
    display: flex;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .code {
    margin: 0;
    padding: var(--sp-2) var(--sp-3);
    /* Four lines, then it scrolls inside itself: the box keeps its height. */
    max-height: calc(4lh + 2 * var(--sp-2));
    overflow: auto;
    border-radius: var(--r-sm);
    background: var(--s0);
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .line {
    display: flex;
    min-width: 0;
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .line.wrap {
    display: block;
    overflow-wrap: anywhere;
  }
  /* Reserved: the box is as tall with a reason, an error or neither. */
  .slot {
    min-height: 1lh;
  }
  .slot.error {
    color: var(--danger);
  }
  .acts {
    display: flex;
    align-items: center;
    gap: var(--btn-gap);
    min-height: var(--ctl);
  }
  .grow {
    flex: 1;
  }
  kbd {
    color: inherit;
    font: inherit;
    font-weight: 400;
  }
</style>
