<script lang="ts">
// "More" at the start of a review's decision bar (docs/specs/redesign-board.md,
// R5): what Reviews offered beside Keep and Discard, out of the way. Keep
// and commit; upload and open a pull request (the existing dialog);
// Explain and Second opinion, read-only agents whose answers show in the
// Summary; and, once one attempt of several is kept, discarding the others.
import { providerName, providers } from "../agents/providers.svelte";
import type { AgentSessions } from "../agents/sessions.svelte";
import { isEnded } from "../agents/status";
import { attemptsLeft, defaultCommitMessage } from "../inbox/describe";
import PrDialog from "../inbox/PrDialog.svelte";
import { canOpenKeptPr, canOpenPr } from "../inbox/pull-request";
import { reviewers } from "../inbox/second-opinion";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import type { ReviewItem } from "../lib/protocol";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import { diffLayout } from "../viewers/side-by-side.svelte";
import type { OpenReview } from "./open-review.svelte";

let {
  review,
  sessions,
  moved = [],
}: {
  review: OpenReview;
  sessions?: AgentSessions;
  /** Choices a narrow bar moves in here, above the rest (Ask for changes, Discard). */
  moved?: { label: string; danger?: boolean; run: () => void }[];
} = $props();

const { transport } = useOvra();
const names = providers(transport);

let open = $state(false);
let committing = $state(false);
let message = $state("");
let prFor = $state<ReviewItem | null>(null);

const inbox = $derived(review.inbox);
const task = $derived(sessions?.name(review.session) ?? "this task");
/** Keep and commit cannot be undone: unlike Keep, it waits until the changes were on screen. */
const one = $derived(review.open.length === 1 && review.shown ? (review.open[0] ?? null) : null);
const prItem = $derived(review.items.find((i) => canOpenPr(i) || canOpenKeptPr(i)) ?? null);
const first = $derived(review.items[0] ?? null);
const offered = $derived(
  first ? reviewers(sessions?.byId.get(review.session)?.agent ?? null, names.startable, first.mode === "isolated") : [],
);
const attempts = $derived(
  first && sessions
    ? attemptsLeft(first, sessions.attempts(review.session), inbox.items, (s) => {
        const status = sessions.byId.get(s)?.status;
        return status === undefined || isEnded(status);
      })
    : null,
);
const rest = $derived(attempts && attempts.kept !== null ? attempts.rest : []);

function close(): void {
  open = false;
  committing = false;
}

function commitFirst(): void {
  if (!one) return;
  message = defaultCommitMessage(one);
  committing = true;
}

async function keepAndCommit(): Promise<void> {
  if (!one || review.busy || !review.shown || !message.trim()) return;
  const looks = review.looksAt(one);
  if (looks.directWaits(one)) return;
  close();
  if (await inbox.approve(one.id, message.trim(), looks.included(one)))
    review.said = `Kept and committed: “${message.trim()}”.`;
}

function explain(): void {
  if (!first) return;
  close();
  review.show(null);
  for (const item of review.items) void review.readersFor(transport).explain.explain(item, task);
}

function opinion(agent: (typeof offered)[number]): void {
  if (!first) return;
  close();
  review.show(null);
  void review.readersFor(transport).opinion.start(first, task, agent);
}

async function discardRest(): Promise<void> {
  close();
  if (!sessions) return;
  for (const session of rest) {
    const item = inbox.items.find((i) => i.session === session && (i.state === "open" || i.state === "published"));
    if (item && !(await inbox.reject(item.id))) return;
    const status = sessions.byId.get(session)?.status;
    if (status && !isEnded(status)) await sessions.stop(session).catch(() => {});
  }
  review.said = rest.length === 1 ? "Discarded the other attempt." : `Discarded the other ${rest.length} attempts.`;
}
</script>

<div class="more">
  <button
    type="button"
    class="btn lg quiet icon"
    aria-label="More"
    aria-haspopup="menu"
    aria-expanded={open}
    data-testid="review-more"
    onclick={() => (open = !open)}><Icon name="more" /></button
  >
  {#if open}
    <div class="place" {@attach inside}>
      <Popover label="More" onclose={close}>
        {#if committing}
          <form
            class="commit"
            onsubmit={(e) => {
              e.preventDefault();
              void keepAndCommit();
            }}
          >
            <label for="review-commit">Commit message</label>
            <textarea id="review-commit" rows="2" bind:value={message}></textarea>
            <div class="buttons">
              <button type="button" class="btn quiet" onclick={close}>Cancel</button>
              <button type="submit" class="btn primary" aria-disabled={!message.trim()}>Keep and commit</button>
            </div>
          </form>
        {:else}
          <div role="menu" aria-label="More">
            {#each moved as item (item.label)}
              <button type="button" role="menuitem" class:danger={item.danger} onclick={() => { close(); item.run(); }}>{item.label}</button>
            {/each}
            {#if one}<button type="button" role="menuitem" onclick={commitFirst}>Keep and commit…</button>{/if}
            {#if prItem}
              <button type="button" role="menuitem" title="Pushes a branch (git push) and opens a pull request" onclick={() => { prFor = prItem; close(); }}
                >Upload and open a pull request…</button
              >
            {/if}
            {#if first && first.files.length > 0}
              <button type="button" role="menuitem" title="An agent explains the changes in plain words. It changes nothing." onclick={explain}
                >Explain in plain words</button
              >
            {/if}
            {#each offered as agent (agent)}
              <button type="button" role="menuitem" title="It reads the changes and lists problems. It changes nothing." onclick={() => opinion(agent)}
                >Second opinion from {providerName(agent)}</button
              >
            {/each}
            {#if rest.length > 0}
              <button type="button" role="menuitem" onclick={() => void discardRest()}
                >{rest.length === 1 ? "Discard the other attempt" : `Discard the other ${rest.length} attempts`}</button
              >
            {/if}
            <button
              type="button"
              role="menuitemcheckbox"
              aria-checked={diffLayout.side}
              title="Old and new side by side, for every diff wide enough"
              data-testid="diff-side-by-side"
              onclick={() => {
                diffLayout.side = !diffLayout.side;
                close();
              }}>Side by side{#if diffLayout.side}<Icon name="check" small />{/if}</button
            >
          </div>
        {/if}
      </Popover>
    </div>
  {/if}
  {#if prFor}
    <PrDialog
      {inbox}
      item={prFor}
      onclose={(said) => {
        prFor = null;
        if (said) review.said = said;
      }}
    />
  {/if}
</div>

<style>
  .more {
    position: relative;
  }
  .place {
    position: absolute;
    bottom: 100%;
    left: 0;
    z-index: 2;
    margin-bottom: var(--sp-2);
  }
  /* The popover is the one surface: no box of its own inside it. */
  [role="menu"],
  .commit {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    min-width: calc(var(--sp-16) * 4);
  }
  [role="menuitem"],
  [role="menuitemcheckbox"] {
    min-height: var(--row);
    padding: 0 var(--sp-3);
    font: var(--t-small);
    color: var(--text);
    text-align: left;
    background: transparent;
    border: 0;
    border-radius: var(--r-sm);
  }
  [role="menuitem"].danger {
    color: var(--danger);
  }
  [role="menuitemcheckbox"] {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-2);
  }
  [role="menuitem"]:hover,
  [role="menuitem"]:focus-visible,
  [role="menuitemcheckbox"]:hover,
  [role="menuitemcheckbox"]:focus-visible {
    background: var(--sel);
  }
  .commit {
    gap: var(--sp-2);
  }
  .commit label {
    font: var(--t-small);
    color: var(--text-2);
  }
  .commit textarea {
    padding: var(--sp-2) var(--sp-3);
    font: var(--t-body);
    color: var(--text);
    background: var(--s1);
    border: 1px solid var(--separator);
    border-radius: var(--r-sm);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
</style>
