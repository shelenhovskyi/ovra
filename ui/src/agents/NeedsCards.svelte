<script lang="ts" module>
import { SvelteMap } from "svelte/reactivity";

/** Answers written on cards and not sent yet, by the card's text; kept while the conversation redraws. */
const drafts = new SvelteMap<string, string>();
/** Words typed in a card's field and not answered yet, by the card's text: each card keeps its own (owner, 2026-12-09). */
const typing = new SvelteMap<string, string>();

/** A step's buttons (the core gives its board question the same: board.rs `asked_item`); a press goes as the label under the card's quote. */
const DONE = "Done";
const HAND_BACK = "Do it for me";
/** What a chip shows for an answer: a press as its button's label (older answers said "Ovra: the person pressed Done."). */
const shown = (answer: string) => /^Ovra: the person pressed (.+)\.$/.exec(answer)?.[1] ?? answer;

/** The press a card's thing gets where the card stands (the Coordinator's Needs you: Look, Answer, Archive). */
export type CardAct = { label: string; run: () => void };
</script>

<script lang="ts">
// A report's Needs you as numbered cards (docs/specs/readable-chat.md, step
// 2): each request its own card with its number and one line, the rest
// folded, and its answer inside. Answers wait on their cards and go as one
// message when the last card has one (or on "Send N answers"), each under a
// quote of its card, so the agent reads what answers what. A card that a
// sent message quotes shows as a chip with that answer.
import PickSeveral from "../kit/PickSeveral.svelte";
import Icon from "../shell/Icon.svelte";
import { renderChatKept } from "./markdown";
import { type QuotedAnswer, quotes, withQuotes } from "./quote";
import type { NeedsItem } from "./sections";

let {
  items,
  answered = [],
  typed = [],
  onsend,
  onreply,
  acts,
  quiet = false,
}: {
  items: NeedsItem[];
  /**
   * The press of each card that is about a thing of its own (a task to look at or answer, tasks to archive), by
   * its number: the card's one action, in place of an answer field (owner, 2026-12-11).
   */
  acts?: ReadonlyMap<number, CardAct>;
  /** Nothing here waits for the person (a part's, which its lead has): no warm edge or numbers. */
  quiet?: boolean;
  /** What the person's later messages quoted and said. */
  answered?: QuotedAnswer[];
  /**
   * The person's later messages in their own words, without a quote: each answers the first card that
   * still waits, the one they were on, and only that one (owner, 2026-12-08).
   */
  typed?: readonly string[];
  /** Sends the answers written on the cards that still wait. */
  onsend?: (text: string) => void;
  /** Reply in chat: the card's text goes above the reply box. */
  onreply?: (quote: string) => void;
} = $props();

/** The sent answer of each card: what a later message said under its quote, else the next words of the person's own. */
const sent = $derived.by(() => {
  const quoted = items.map((item) => [...answered].reverse().find((a) => quotes(a.quote, item.text))?.answer ?? null);
  let next = 0;
  // A card with a press of its own takes no typed words: its press answers it.
  return quoted.map((answer, i) => answer ?? (acts?.has(items[i]?.n ?? 0) ? null : (typed[next++] ?? null)));
});
const draftOf = (item: NeedsItem) => drafts.get(item.text) ?? null;
/** The cards that wait for an answer: one with a press of its own is answered by that press. */
const open = $derived(items.filter((item, i) => sent[i] === null && !acts?.has(item.n)));
const ready = $derived(open.filter((item) => draftOf(item) !== null));

let opened = $state<number | null>(null);
const wordsOf = (item: NeedsItem) => typing.get(item.text) ?? "";

function save(item: NeedsItem, value = wordsOf(item).trim()): void {
  if (!value) return;
  drafts.set(item.text, value);
  typing.delete(item.text);
  // The last card answered: all of them go at once.
  if (onsend && open.every((o) => draftOf(o) !== null)) send();
}

function send(): void {
  if (!onsend || ready.length === 0) return;
  const pairs = ready.map((item) => ({ quote: item.text, answer: draftOf(item) ?? "" }));
  for (const item of ready) drafts.delete(item.text);
  onsend(withQuotes(pairs));
}

function change(item: NeedsItem): void {
  typing.set(item.text, draftOf(item) ?? "");
  drafts.delete(item.text);
}

/** The first card that still waits: the one the keyboard and the eye go to. */
const next = $derived(open.find((item) => draftOf(item) === null)?.n ?? null);
</script>

<div class="cards" class:quiet role="list" data-testid="needs-cards">
  {#each items as item, i (item.n)}
    {@const answer = sent[i] ?? draftOf(item)}
    {@const act = acts?.get(item.n)}
    {#if answer !== null}
      <div role="listitem" class="chip" class:sent={sent[i] !== null} data-testid="needs-answered">
        <span class="num">{item.n}</span>
        <span class="mark"><Icon name="check" small /></span>
        <span class="title-cut">{item.title}</span>
        <span class="answer">{shown(answer)}</span>
        {#if sent[i] === null}
          <button type="button" class="btn quiet sm" onclick={() => change(item)}>Change</button>
        {/if}
      </div>
    {:else}
      <div role="listitem" class="card" class:next={onsend && !quiet && next === item.n} data-testid="needs-card">
        <span class="num" aria-hidden="true">{item.n}</span>
        <div class="main">
          <div class="head">
            <span class="title"><span class="visually-hidden">{`${item.n}. `}</span>{item.title}</span>
            {#if onreply}
              <button
                type="button"
                class="icon-btn"
                title="Reply in chat"
                aria-label="Reply in chat"
                data-find-skip
                data-testid="needs-reply"
                onclick={() => onreply(item.text)}><Icon name="reply" small /></button
              >
            {/if}
            {#if item.details}
              <button
                type="button"
                class="icon-btn"
                class:turned={opened === item.n}
                title={opened === item.n ? "Hide details" : "Details"}
                aria-label="Details"
                aria-expanded={opened === item.n}
                data-find-skip
                onclick={() => (opened = opened === item.n ? null : item.n)}><Icon name="chevron" small /></button
              >
            {/if}
          </div>
          {#if item.details}
            <!-- Kept in the page while folded, so find in the conversation reaches it and opens it. -->
            <div
              class="details"
              hidden={opened !== item.n}
              data-find-reveal
              {@attach (el) => {
                const show = () => (opened = item.n);
                el.addEventListener("findreveal", show);
                return () => el.removeEventListener("findreveal", show);
              }}
            >
              <!-- Safe: renderChatKept escapes raw HTML and keeps only an allowlist of tags and attributes. -->
              {@html renderChatKept(item.details)}
            </div>
          {/if}
          {#if act}
            <div class="buttons" data-find-skip>
              <button type="button" class="btn" data-testid="needs-act" onclick={act.run}>{act.label}</button>
            </div>
          {:else if onsend && item.todo}
            <!-- A step only the person's hands can do: no question to answer, a press when it is done or to hand it back. -->
            <div class="buttons" data-find-skip>
              <button type="button" class="btn" data-testid="needs-done" onclick={() => save(item, DONE)}
                ><Icon name="check" small />{DONE}</button
              >
              <button type="button" class="btn quiet" data-testid="needs-hand-back" onclick={() => save(item, HAND_BACK)}
                >{HAND_BACK}</button
              >
            </div>
          {:else if onsend && item.several}
            <!-- Several may be picked: ticks and one Answer (owner, 2026-12-08). -->
            <div data-find-skip>
              <PickSeveral
                options={item.options.map((o) => o.label)}
                recommended={item.options.findIndex((o) => o.recommended)}
                label={item.title}
                onanswer={(text) => save(item, text)}
              />
            </div>
          {:else if onsend && item.options.length > 0}
            <div class="buttons" role="group" aria-label={item.title} data-find-skip>
              {#each item.options as option (option.label)}
                <button
                  type="button"
                  class="btn wrap"
                  class:quiet={!option.recommended}
                  title={option.recommended ? "Suggested" : undefined}
                  data-testid="needs-option"
                  onclick={() => save(item, option.label)}>{option.label}</button
                >
              {/each}
            </div>
          {/if}
          {#if onsend && !item.todo && !act}
            <form
              class="answer-row"
              data-find-skip
              onsubmit={(event) => {
                event.preventDefault();
                save(item);
              }}
            >
              <input
                class="field"
                aria-label="Answer {item.n}"
                placeholder={item.options.length > 0 ? "Or answer in your words" : "Answer in your words"}
                value={wordsOf(item)}
                oninput={(event) => typing.set(item.text, event.currentTarget.value)}
              />
              <button type="submit" class="btn" disabled={!wordsOf(item).trim()}>Answer</button>
            </form>
          {/if}
        </div>
      </div>
    {/if}
  {/each}
</div>
{#if onsend && ready.length > 0 && ready.length < open.length}
  <div class="send-row">
    <button type="button" class="btn sm" data-testid="needs-send" onclick={send}
      >Send {ready.length} {ready.length === 1 ? "answer" : "answers"} now</button
    >
  </div>
{/if}

<style>
  .cards {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .card {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--sp-3);
    padding: var(--sp-4) var(--sp-5);
    /* The card everything that waits has (owner picked E, 2026-12-10). */
    border-radius: var(--r-xl);
    box-shadow: 0 0 0 1px var(--separator);
  }
  /* The one that waits first: a warm edge, the only colour on the cards. */
  .card.next {
    box-shadow: 0 0 0 1px var(--waits);
  }
  /* Its lead has them: numbers in the text colour, as nothing waits for the person. */
  .quiet .num {
    background: var(--s3);
    color: var(--text-2);
  }
  .num {
    display: grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--warn-soft);
    color: var(--waits);
    font-size: 12px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .main {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .head {
    display: flex;
    align-items: flex-start;
    gap: var(--sp-1);
    min-height: 22px;
  }
  .title {
    flex: 1;
    min-width: 0;
    font-weight: 500;
    line-height: 22px;
  }
  .icon-btn {
    all: unset;
    display: grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 22px;
    border-radius: var(--r-xs);
    color: var(--text-3);
    cursor: pointer;
  }
  .icon-btn:hover {
    background: var(--btn);
    color: var(--text);
  }
  .icon-btn:focus-visible {
    outline: 2px solid var(--accent);
  }
  .icon-btn.turned {
    transform: rotate(180deg);
  }
  .details {
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .details > :global(:last-child) {
    margin-bottom: 0;
  }
  .buttons {
    display: flex;
    flex-wrap: wrap;
    gap: var(--btn-gap);
  }
  /* A long option takes more lines inside the card, never runs past its edge. */
  .buttons > .btn {
    max-width: 100%;
  }
  .answer-row {
    display: flex;
    gap: var(--btn-gap);
  }
  /* A capsule field, as the task footer's answer. */
  .field {
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    min-height: var(--ctl);
    padding: 0 var(--sp-4);
    color: var(--text);
    font: var(--t-body);
    background: var(--s0);
    border: 1px solid var(--separator);
    border-radius: var(--r-control);
  }
  .chip {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: max-content;
    max-width: 100%;
    padding: 2px var(--sp-2) 2px 2px;
    border-radius: var(--r-control);
    background: var(--btn);
    color: var(--text-2);
    font-size: var(--fs-ui-sm);
  }
  .chip.sent {
    background: var(--ok-soft);
  }
  .chip .num {
    width: 20px;
    height: 20px;
    font-size: 11px;
    background: var(--s3);
    color: var(--text-2);
  }
  .chip.sent .num {
    background: var(--ok);
    color: var(--accent-ink);
  }
  .mark {
    display: inline-flex;
    color: var(--ok);
  }
  .title-cut {
    min-width: 0;
    max-width: 40ch;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .answer {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--text);
    font-weight: 500;
  }
  .send-row {
    margin-top: var(--sp-2);
  }
</style>
