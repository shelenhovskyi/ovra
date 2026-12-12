<script lang="ts" module>
import { registerContextKeys } from "../keys/context-keys";

// The box's own keys, for Settings > Keyboard; the box handles them itself.
registerContextKeys(
  [
    { keys: "Mod+Enter", title: "Allow once" },
    { keys: "Mod+Backspace", title: "Deny" },
    { keys: "Enter", title: "Deny and send the reason (in its field)" },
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
import { tick } from "svelte";
import { formatShortcut, isApple, matchesShortcut, parseShortcut } from "../keys/shortcut";
import Cut from "../kit/Cut.svelte";
import ResultLine from "../kit/ResultLine.svelte";
import { thisComputer } from "../access/here.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import Popover from "../kit/Popover.svelte";
import type { Decision } from "../lib/protocol";
import { siteKey, toolKey } from "../needs/queue";
import { ProjectPolicy, reason } from "../policy/policy.svelte";
import { useOvra } from "../shell/context";
import {
  allowLabel,
  alwaysOffer,
  coversLine,
  type Asked,
  boxText,
  uncontainedLine,
  identical,
  optInLabel,
  optInLine,
  refusedLine,
  resultText,
  sameRule,
  savedText,
  whereShown,
} from "./box";
import { ARM_MS, approvalQueue } from "./queue.svelte";

let {
  asked,
  where = "",
  runs = "",
  compact = false,
  page = false,
  onanswer,
}: {
  asked: Asked;
  /** The folder or repository it works in: "in its copy of spark-api". */
  where?: string;
  /**
   * Where the request runs, said on the box: "your folder spark-api" or "its
   * copy of spark-api". The same Allow edits a scratch copy in one task and
   * the person's own files in another. Shown in place of `where`.
   */
  runs?: string;
  /** Inside the Needs you list: no key hints, the agent's words may wrap. */
  compact?: boolean;
  /**
   * The open task's own request: its keys work from anywhere on the page that
   * is not a text field, another request or a menu, not only inside the box.
   */
  page?: boolean;
  /**
   * After the core took the answer, with the request as it was asked: the
   * place that drew this box may be gone by then (the request resolved),
   * and its own values with it. `said` is what the answer did, as the box
   * says it (a saved rule says so).
   */
  onanswer?: (decision: Decision, asked: Asked, said: string) => void;
} = $props();

const { transport } = useOvra();
const queue = approvalQueue(transport);
const browsers = sessionBrowsers(transport);
const apple = isApple();
const ALLOW = parseShortcut("Mod+Enter", apple);
const DENY = parseShortcut("Mod+Backspace", apple);

const text = $derived(boxText(asked));
const shownWhere = $derived(whereShown(asked, runs, where));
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
const sessions = agentSessions(transport);
/** "Always allow" as the core offers it; not in the Needs you list, where the box is small. */
const offer = $derived(asked.kind === "tool" && !compact ? alwaysOffer(asked.request, where) : null);
const refused = $derived(asked.kind === "tool" && !compact ? refusedLine(asked.request) : null);
/** Always allow for an agent no sandbox contains: the rule lets it run with the person's access. */
const uncontained = $derived.by(() => {
  const info = asked.kind === "tool" ? sessions.byId.get(asked.request.session) : undefined;
  return offer !== null && info !== undefined ? uncontainedLine(info) : null;
});
const computer = thisComputer(transport);
/** The first press of an opt-in "Always allow": the risk shows and the second press turns saved answers on. */
let confirming = $state<{ id: string; prefix: boolean } | null>(null);
let armTimer: ReturnType<typeof setTimeout> | undefined;
$effect(() => () => clearTimeout(armTimer));
/** The slot line's id: unique per box, also when one request shows in two boxes. */
const slotId = $props.id();
/** The request it was shown for: a box that now shows another request shows that one's buttons. */
const requestId = $derived(asked.kind === "tool" ? asked.request.id : null);
$effect(() => {
  if (confirming && confirming.id !== requestId) stopOptIn();
});
/** The second press is not the first one repeated (a double click, a held key). */
let confirmArmed = $state(false);
let confirmButton = $state<HTMLButtonElement>();
/** The reserved line: what Always allow means, why Ovra asks (Auto's list, before why Always allow is not offered). */
const slot = $derived.by(() => {
  if (answered) return "";
  if (confirming) return optInLine(computer.here.computer, where);
  const covers = offer ? coversLine(offer) : "";
  const rest = uncontained || offer?.note || (text.why ? `Why it asks: ${text.why}` : (refused ?? ""));
  return [covers, rest].filter(Boolean).join(" ");
});
/** The reason sits beside Deny and Allow, unless Always allow or the opt-in's buttons take that room. */
const inlineSlot = $derived(offer === null && confirming === null);
/** The rule an "Always allow" saved: `prefix` for the prefix rule. */
let saved = $state<{ prefix: boolean } | null>(null);
let undone = $state(false);
let undoing = $state(false);
let menu = $state(false);
const result = $derived.by(() => {
  if (!answered) return "";
  if (undone)
    return `Allowed once. The rule is removed: next time it asks again.${offer?.optIn ? " Saved answers stay on: turn them off in Settings > Access." : ""}`;
  if (saved && offer) return savedText(offer, saved.prefix, where);
  return resultText(answered, asked);
});

/** "× 3": the same call asked three times, answered one at a time. */
const same = $derived(asked.kind === "tool" && waits ? identical(queue.pending, asked.request) : 0);

/** Sends the answer; true once the core took it. */
async function send(decision: Decision, always: boolean, prefix: boolean, note?: string): Promise<boolean> {
  if (asked.kind === "tool") {
    const optIn = always && offer?.optIn === true && confirming?.id === asked.request.id;
    if (await queue.answer(asked.request.id, decision, note, always, prefix, optIn)) return true;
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

/** "Deny and explain…" is open: one field for the reason holds the buttons' row. */
let explaining = $state(false);
let note = $state("");
let noteField = $state<HTMLInputElement>();
let box = $state<HTMLElement>();
/** The request's text: two lines high, and cut (`cut`) when it holds more, until shown whole (SEC-8), at most half the window. */
let code = $state<HTMLPreElement>();
let cut = $state(false);
/** Scrolled to its end: nothing below is faded any more. */
let atEnd = $state(false);
/** The brief shown: another request in the same box starts folded again. */
let briefFor = $state<string | null>(null);
const briefShown = $derived(text.brief !== "" && briefFor === text.brief);
/** The text shown whole: another request in the same box starts cut again. */
let wholeFor = $state<string | null>(null);
const whole = $derived(wholeFor === text.code);
function measure(): void {
  if (!code) return;
  cut = code.scrollHeight > code.clientHeight + 1;
  atEnd = code.scrollTop + code.clientHeight >= code.scrollHeight - 1;
}
$effect(() => {
  const node = code;
  void text.code;
  if (!node) {
    // No request text (a task for another project): nothing is cut.
    cut = false;
    atEnd = false;
    return;
  }
  if (whole) return;
  // A new request reads from its start: never left scrolled to the end of the one before.
  node.scrollTop = 0;
  measure();
  const observer = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
  observer?.observe(node);
  return () => observer?.disconnect();
});
/** The Deny carried the person's reason, for the result line. */

async function explain(): Promise<void> {
  menu = false;
  explaining = true;
  await tick();
  noteField?.focus();
}

/** Back to the buttons, the focus on the box (its keys work again). */
async function unexplain(): Promise<void> {
  explaining = false;
  note = "";
  await tick();
  box?.focus();
}

function noteKeydown(event: KeyboardEvent): void {
  if (event.isComposing) return;
  if (event.code === "Escape") {
    // The field's, not the sheet's: the Escape only leaves the field.
    event.preventDefault();
    event.stopPropagation();
    void unexplain();
  } else if ((event.code === "Enter" || event.code === "NumpadEnter") && !event.repeat) {
    event.preventDefault();
    void answer("deny", false, false, note.trim() || undefined);
  }
}

/** An opt-in "Always allow": the first press only shows the risk and the button that turns saved answers on. */
async function askOptIn(prefix: boolean): Promise<void> {
  menu = false;
  if (!armed || answered !== null || sending || gone) return;
  if (asked.kind !== "tool") return;
  stopOptIn();
  confirming = { id: asked.request.id, prefix };
  armTimer = setTimeout(() => (confirmArmed = true), ARM_MS);
  await tick();
  confirmButton?.focus();
}

async function cancelOptIn(): Promise<void> {
  stopOptIn();
  await tick();
  box?.focus();
}

function stopOptIn(): void {
  clearTimeout(armTimer);
  confirming = null;
  confirmArmed = false;
}

function optInKeydown(event: KeyboardEvent): void {
  held(event);
  if (event.code !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  void cancelOptIn();
}

function pressAlways(prefix: boolean): void {
  if (offer?.optIn) void askOptIn(prefix);
  else void answer("allow", true, prefix);
}

async function answer(decision: Decision, always = false, prefix = false, reasonText?: string): Promise<void> {
  menu = false;
  if (!armed || answered !== null || sending || gone) return;
  if (always && offer?.optIn && (confirming?.id !== requestId || !confirmArmed)) return;
  // A press meant for another request's opt-in never answers this one.
  if (always && confirming !== null && confirming.id !== requestId) return;
  // Allow once or Deny while the opt-in shows: saved answers stay off.
  if (!always) stopOptIn();
  failed = null;
  sending = true;
  // Read before the answer goes: the box may be gone, with its values, when it comes back.
  const what = asked;
  const was = { offer, where };
  const sent = await send(decision, always, prefix, reasonText);
  sending = false;
  if (sent) {
    if (always) saved = { prefix };
    answered = decision;
    const said = always && was.offer ? savedText(was.offer, prefix, was.where) : resultText(decision, what);
    // Nothing to say in the buttons' place: the keyboard stays on the box, not on the page.
    if (!said) void tick().then(() => box?.focus());
    onanswer?.(decision, what, said);
  }
}

/** Takes the saved rule out of the project's policy again; the command that ran stays run. */
async function undoRule(): Promise<void> {
  if (!saved || !offer || asked.kind !== "tool" || undoing) return;
  const rule = saved.prefix && offer.prefix ? offer.prefix : offer.rule;
  const policy = new ProjectPolicy(transport);
  undoing = true;
  failed = null;
  try {
    await policy.show(asked.request.project);
    const rules = policy.rules;
    // A failed read keeps its reason instead of throwing: never claim a removal it could not see.
    if (rules === null || policy.error) throw new Error(policy.error ?? "The rules could not be read.");
    const kept = rules.filter((r) => !(r.from_approval && sameRule(r, rule)));
    if (kept.length === rules.length) {
      failed = "No saved rule to remove: it is not in this project's rules.";
      return;
    }
    await policy.save(kept, rules);
    undone = true;
  } catch (err) {
    failed = `Could not remove the rule: ${reason(err)}`;
  } finally {
    undoing = false;
    policy.dispose();
  }
}

/** A held key repeats onto whatever has focus next (the menu's first item): it never saves a rule. */
function held(event: KeyboardEvent): void {
  if (event.repeat) event.preventDefault();
}

function inField(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)
  );
}

function keydown(event: KeyboardEvent): void {
  // A held key repeats onto the next request once this one is answered: never its answer.
  if (event.defaultPrevented || event.repeat || inField(event.target)) return;
  // Not from a menu opened in the box (Always allow's): its own buttons take the keys.
  if (event.target instanceof Element && event.target.closest('[role="dialog"]')) return;
  const decision = ALLOW && matchesShortcut(event, ALLOW) ? "allow" : DENY && matchesShortcut(event, DENY) ? "deny" : null;
  if (!decision) return;
  event.preventDefault();
  void answer(decision);
}

/**
 * The open task's request answers its keys from the rest of the page too: a press
 * there (the task list, the transcript, nothing focused) means this request, the
 * only one in view. A text field keeps its own keys; another request, a menu or a
 * dialog keeps them for itself.
 */
function pageKeydown(event: KeyboardEvent): void {
  if (!page || event.defaultPrevented) return;
  const target = event.target instanceof Element ? event.target : null;
  if (target?.closest('[data-testid="approval-box"], [role="dialog"], [role="menu"], [role="listbox"]')) return;
  if (document.querySelector('[role="dialog"][aria-modal="true"], dialog[open]')) return;
  keydown(event);
}
</script>

<svelte:window onkeydown={pageKeydown} />

<!-- The keys belong to the box while focus is inside it, and to the open task's request from the rest of the page (`page`). -->
<!-- A group, not a region (section): several boxes in the Needs you list would be landmarks with one name. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  role="group"
  class="box"
  class:compact
  data-testid="approval-box"
  data-need={key}
  tabindex="-1"
  bind:this={box}
  aria-label="Approval: {text.head}"
  onkeydown={keydown}
>
  <div class="top">
    <span class="head" class:waits={answered === null && !gone}>{answered === null && !gone ? text.head : text.past}</span>
    {#if same > 1}<span class="where" title="{same} identical requests, answered one at a time">× {same}</span>{/if}
    {#if shownWhere}<span class="where" data-testid="approval-runs"><Cut text="in {shownWhere}" /></span>{/if}
    {#if asked.kind === "tool" && answered === null && !gone && !explaining}
      <span class="grow"></span>
      <button type="button" class="btn quiet sm" data-testid="approval-explain" aria-disabled={!armed} onclick={() => void explain()}
        >Deny and explain…</button
      >
    {/if}
    {#if saved && !undone}
      <span class="grow"></span>
      <button type="button" class="btn quiet sm" data-testid="approval-undo-rule" disabled={undoing} onclick={() => void undoRule()}
        >Undo the rule</button
      >
    {/if}
  </div>
  {#if text.code}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre class="code" class:cut={cut && !whole && !atEnd} class:whole tabindex="0" data-region aria-label="What it wants to do" onscroll={measure} bind:this={code}>{text.code}</pre>
  {/if}
  <!-- A task for another project: what it does in plain words, its brief folded under them as the agent wrote it. -->
  {#if text.plain}
    <p class="plain" data-testid="approval-plain">{text.plain}</p>
  {/if}
  {#if text.brief}
    <div class="under">
      <p class="line"><Cut text={text.note} /></p>
      <button type="button" class="btn quiet sm more" data-testid="approval-brief" aria-expanded={briefShown} onclick={() => (briefFor = briefShown ? null : text.brief)}
        >{briefShown ? "Hide brief" : "Show brief"}</button
      >
    </div>
    {#if briefShown}
      <!-- Word for word, never rendered: Markdown would hide a link's target or a reference line the new agent still reads. -->
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="brief" tabindex="0" data-region aria-label="The task's brief" data-testid="approval-brief-text">{text.brief}</div>
    {/if}
  {/if}
  <!-- The agent's words and Show all share one line under the request. -->
  {#if text.says || cut}
    <div class="under">
      {#if text.says}
        <p class="line" class:wrap={compact}>{#if compact}The agent says: {text.says}{:else}<Cut text="The agent says: {text.says}" />{/if}</p>
      {/if}
      <!-- Its end is where a second command or host would be: a cut request says so, and shows the rest in place. -->
      {#if cut}
        <button type="button" class="btn quiet sm more" data-testid="approval-whole" aria-expanded={whole} onclick={() => (wholeFor = whole ? null : text.code)}
          >{whole ? "Show less" : "Show all"}</button
        >
      {/if}
    </div>
  {/if}
  <!-- Read whole, never cut: the reason it asks is what the person decides on, and the opt-in's risk is a project-wide loosening (SEC-9).
       Beside the buttons when nothing else sits there; its own line above them with Always allow or the opt-in's long buttons. -->
  {#if !inlineSlot || (explaining && failed)}
    <p class="line slot wrap" class:error={failed !== null} data-testid="approval-slot" id={slotId}>{failed ?? slot}</p>
  {/if}
  <div class="acts" class:wrap={confirming !== null}>
    {#if answered}
      {#if result}<ResultLine text={result} />{/if}
    {:else if gone}
      <p class="line" role="status">No longer waits: it was answered elsewhere.</p>
    {:else if explaining}
      <input
        class="note"
        type="text"
        aria-label="Why not: sent to the agent with the Deny"
        placeholder="Why not? The agent reads it."
        bind:this={noteField}
        bind:value={note}
        onkeydown={noteKeydown}
      />
      <button type="button" class="btn quiet" onclick={() => void unexplain()}>Cancel</button>
      <button
        type="button"
        class="btn"
        aria-disabled={!armed}
        onclick={() => void answer("deny", false, false, note.trim() || undefined)}>Deny</button
      >
    {:else}
      {#if confirming}
        <button
          type="button"
          class="btn"
          data-testid="approval-saved-answers"
          aria-disabled={!confirmArmed}
          aria-describedby={slotId}
          bind:this={confirmButton}
          onkeydown={optInKeydown}
          onclick={() => void answer("allow", true, confirming?.prefix ?? false)}
          ><Cut
            text={optInLabel(where, confirming.prefix ? (offer?.prefix?.match ?? null) : null)}
          /></button
        >
        <button type="button" class="btn quiet" data-testid="approval-saved-answers-cancel" onclick={() => void cancelOptIn()}
          >Cancel</button
        >
      {/if}
      {#if inlineSlot}
        <p class="line slot wrap grow" class:error={failed !== null} data-testid="approval-slot" id={slotId}>{failed ?? slot}</p>
      {:else}
        <span class="grow"></span>
      {/if}
      <button
        type="button"
        class="btn"
        aria-disabled={!armed}
        aria-keyshortcuts={apple ? "Meta+Backspace" : "Control+Backspace"}
        title="Deny ({formatShortcut('Mod+Backspace', apple)}{page ? '' : ', while this box has focus'})"
        onclick={() => void answer("deny")}>Deny</button
      >
      <button
        type="button"
        class="btn primary"
        aria-disabled={!armed}
        aria-keyshortcuts={apple ? "Meta+Enter" : "Control+Enter"}
        title="{allowLabel(asked)} ({formatShortcut('Mod+Enter', apple)}{page ? '' : ', while this box has focus'})"
        onclick={() => void answer("allow")}
        >{allowLabel(asked)}</button
      >
      <!-- After Allow once in the Tab order: Tab then Enter never reaches the widest answer first (KEY-6). Drawn on the left on purpose (order: -1): do not move it back before Deny. -->
      {#if !confirming && offer}
        <span class="always">
          <button
            type="button"
            class="btn quiet"
            data-testid="approval-always"
            aria-disabled={!armed}
            onkeydown={held}
            onclick={() => pressAlways(false)}>Always allow</button
          >
          {#if offer.prefix}
            <button
              type="button"
              class="btn quiet icon"
              data-testid="approval-always-more"
              aria-label="Other ways to always allow"
              aria-haspopup="menu"
              aria-expanded={menu}
              onclick={() => (menu = !menu)}>▾</button
            >
            {#if menu}
              <div class="menu">
                <Popover label="Always allow" onclose={() => (menu = false)}>
                  <div role="menu">
                    <button
                      type="button"
                      role="menuitem"
                      class="item"
                      onkeydown={held}
                      onclick={() => pressAlways(false)}
                      >{offer.menu?.exact ?? "Exactly this command"}</button
                    >
                    <button
                      type="button"
                      role="menuitem"
                      class="item"
                      data-testid="approval-always-prefix"
                      onkeydown={held}
                      onclick={() => pressAlways(true)}
                      >{#if offer.menu}<span class="cut">{offer.menu.wider}</span><span class="hint"
                          >{offer.menu.hint}</span
                        >{:else}<span class="cut">Prefix rule: anything that starts with <code>{offer.prefix.match}</code></span
                        ><span class="hint">Wider than this one command. Runs whatever this project's scripts say.</span
                        >{/if}</button
                    >
                  </div>
                </Popover>
              </div>
            {/if}
          {/if}
        </span>
      {/if}
    {/if}
  </div>
</div>

<style>
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    min-width: 0;
    padding: var(--sp-3) var(--pad-panel);
    border-radius: var(--r-sm);
    background: var(--s2);
    box-shadow: inset 0 0 0 1px var(--separator);
    /* Calm motion: it rises into place, then a warm ring widens and fades
       once (on ::after, so the focus ring is never covered). Never a loop. */
    position: relative;
    animation: ask-in var(--dur-3) var(--ease-out);
  }
  .box::after {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    pointer-events: none;
    content: "";
    animation: ask-ring calc(var(--dur-3) * 3.5) ease-out var(--dur-3);
  }
  @keyframes ask-in {
    from {
      opacity: 0;
      transform: translateY(9px);
    }
  }
  @keyframes ask-ring {
    from {
      box-shadow: 0 0 0 0 var(--warn-soft);
    }
    40% {
      box-shadow: 0 0 0 6px var(--warn-soft);
    }
    to {
      box-shadow: 0 0 0 10px transparent;
    }
  }
  .box.compact {
    background: var(--s1);
  }
  /* One line: on a narrow centre the place is cut first, never run under the button. */
  .top {
    display: flex;
    align-items: baseline;
    gap: var(--sp-2);
    min-width: 0;
  }
  .top > :global(*) {
    flex-shrink: 0;
  }
  .top > .where {
    flex-shrink: 100;
  }
  /* Past a cut place, a long question wraps under itself rather than push the button out. */
  .top > .head {
    flex: 0 1 auto;
    min-width: 0;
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
    /* Two lines, then it is cut until shown whole: the box keeps its height. */
    max-height: calc(2lh + 2 * var(--sp-2));
    overflow: auto;
    border-radius: var(--r-sm);
    background: var(--s0);
    font-family: var(--mono);
    font-size: var(--fs-ui-sm);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  /* Fades out at its foot while more follows below. */
  .code.cut {
    mask-image: linear-gradient(to bottom, #000 calc(100% - 1lh), transparent);
  }
  .plain {
    margin: 0;
    overflow-wrap: anywhere;
  }
  /* The brief in the UI font, its lines kept; it scrolls inside itself past half the window: the buttons stay on screen. */
  .brief {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    max-height: 50vh;
    overflow: auto;
    padding: var(--sp-2) var(--sp-3);
    border-radius: var(--r-sm);
    background: var(--s0);
    font-size: var(--fs-ui-sm);
  }
  /* Whole, it still scrolls inside itself past half the window: the buttons stay on screen. */
  .code.whole {
    max-height: 50vh;
  }
  .under {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
  }
  .under > .line {
    flex: 1;
  }
  .more {
    flex: none;
    margin-left: auto;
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
  /* Reserved: the box keeps a line for a reason, an error or neither. */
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
  /* The opt-in's buttons are long: the row wraps rather than run past the box. */
  .acts.wrap {
    flex-wrap: wrap;
  }
  .grow {
    flex: 1;
  }
  .note {
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    height: var(--ctl);
    padding: 0 var(--sp-3);
    color: var(--text);
    font: var(--t-body);
    background: var(--s0);
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
  }
  .always {
    order: -1;
    position: relative;
    display: flex;
    min-width: 0;
  }
  /* The long "Always allow …" label is cut at its middle; it never runs under Deny. */
  .always > .btn:first-child {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    margin-left: calc(-1 * var(--sp-4));
  }
  .menu {
    position: absolute;
    z-index: 10;
    bottom: calc(100% + var(--sp-1));
    left: 0;
    width: calc(var(--sp-12) * 8);
  }
  .item {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
  }
  .item:hover,
  .item:focus-visible {
    background: var(--s3);
  }
  .item code {
    font-family: var(--mono);
  }
  .cut {
    overflow-wrap: anywhere;
  }
  .hint {
    color: var(--text-2);
    font: var(--t-caption);
  }
</style>
