<script lang="ts">
// One file of a task's review (docs/specs/redesign-board.md, R3): a header
// that stays while the diff scrolls, with Previous and Next first and "Mark
// as read" of a fixed width (it says "Read" in the same space), then the
// diff, part by part (`HunkDiff`). A click on a line number writes a
// comment; comments go with "Ask for changes". All changes or the agent's
// last step only, where it had an earlier one.
// A protected file's diff counts as seen only when it was read from the
// version of the files Keep would land (`ProtectedLooks.saw`).
// In a stream (`stream`: every file of a small review one under another, in
// a narrow side) it has no Previous and Next: the person scrolls, and a
// protected file counts as seen only once its diff came into view.
import { untrack } from "svelte";
import { protectedReason } from "../inbox/describe";
import HunkDiff from "../inbox/HunkDiff.svelte";
import { message } from "../inbox/reviews.svelte";
import { riskReason } from "../inbox/risk";
import { fileSteps, stepOf } from "../inbox/steps";
import Cut from "../kit/Cut.svelte";
import { useOvra } from "../shell/context";
import Icon from "../shell/Icon.svelte";
import PatchView from "../viewers/PatchView.svelte";
import { movedFrom } from "../viewers/patch";
import CopyFile from "./CopyFile.svelte";
import { shapeOf } from "./copy-file";
import { onlyMoved, type ReviewFile } from "./model";
import type { OpenReview } from "./open-review.svelte";

let { review, file, stream = false }: { review: OpenReview; file: ReviewFile; stream?: boolean } = $props();

const { transport } = useOvra();

/** The heading's id, one per file: a stream shows several. */
const headingId = $derived(`review-file-name-${file.key.replace(/[^\w-]/g, "_")}`);

const inbox = $derived(review.inbox);
const item = $derived(file.item);
let lastStep = $state(false);
let diff = $state<{ key: string; patch: string | null; fingerprint: string | null; error: string | null } | null>(null);
/** In a stream, whether the diff came into view in this pane's life; alone, it always is. */
let looked = $state(false);

/** This file and side; `key` adds the review's version, which moves with every file change in the project. */
const which = $derived(`${item.id}\n${file.file.path}\n${lastStep}\n`);
const key = $derived(`${which}${inbox.changes}`);
$effect(() => {
  const at = key;
  const [shown, path, step] = [item, file.file, lastStep];
  // Drawn from the copy instead (`shape`): no diff to load.
  if (shape) return;
  let live = true;
  untrack(() => {
    inbox
      .diff(shown.id, path.path, step)
      .then(({ patch, fingerprint }) => {
        if (!live) return;
        diff = { key: at, patch, fingerprint, error: null };
      })
      .catch((err) => {
        if (live) diff = { key: at, patch: null, fingerprint: null, error: message(err) };
      });
  });
  return () => {
    live = false;
  };
});

/** The latest diff of this file and side: an older one stays up while it reloads, so the diff and its scroll stay put. */
const shown = $derived(diff?.key.startsWith(which) ? diff : null);
$effect(() => {
  if (!shown || shown.error || lastStep || (stream && !looked)) return;
  const [at, path, fingerprint] = [item, file.file, shown.fingerprint];
  untrack(() => review.looksAt(at).saw(at, path, fingerprint));
});

/** Notes when the diff is in view; where nothing lays out (no IntersectionObserver), it never is. */
function watchView(node: HTMLElement): (() => void) | undefined {
  if (!stream || typeof IntersectionObserver === "undefined") return;
  const observer = new IntersectionObserver((entries) => {
    if (entries.some((e) => e.isIntersecting)) looked = true;
  });
  observer.observe(node);
  return () => observer.disconnect();
}
const busy = $derived(inbox.busy.includes(item.id));
const deciding = $derived(item.state === "open" || item.state === "published");
const read = $derived(review.read.has(file.key));
const why = $derived(
  file.file.protected ? `Can run code or change agent rules: ${protectedReason(file.file)}.` : riskReason(file.file),
);
const where = $derived(
  [review.list.repos.length > 1 ? review.name(item.project) : "", file.folder].filter(Boolean).join(" · "),
);
const discardable = $derived.by((): true | string => {
  if (lastStep) return "Parts are discarded from All changes.";
  if (file.file.kind === "renamed") return "A renamed file is kept or discarded with the whole review.";
  if (item.mode === "direct" && file.file.by !== "agent")
    return "This file was changed outside the agent too, so its parts are not discarded here: edit it yourself.";
  return true;
});
const steps = $derived(fileSteps(review.messagesOf(file.item), file.file.path));
/** An image, or a new table, is drawn from the task's copy instead of its diff. */
const shape = $derived(deciding && !lastStep ? shapeOf(file.file.path, file.file.kind) : null);
</script>

<article class="file" data-testid="review-file" aria-labelledby={headingId}>
  <header class:flat={stream}>
    <div class="title">
      <h3 id={headingId}><Cut text={file.name} middle /></h3>
      {#if where}<span class="where"><Cut text={where} middle /></span>{/if}
    </div>
    {#if !stream}
      <button type="button" class="btn quiet icon" aria-label="Previous file" title="Previous file (Alt+↑)" onclick={() => review.step(-1)}
        ><Icon name="chevron-left" /></button
      >
      <button type="button" class="btn quiet icon" aria-label="Next file" title="Next file (Alt+↓)" onclick={() => review.step(1)}
        ><Icon name="chevron-right" /></button
      >
    {/if}
    {#if !onlyMoved(file.file)}
      <!-- A file that only moved counts as read by itself: nothing to mark. -->
      <button type="button" class="btn mark" class:sm={stream} aria-pressed={read} data-testid="review-mark-read" onclick={() => review.toggleRead(file)}>
        <span class:shown={!read}>Mark as read</span><span class:shown={read}><Icon name="check" small />Read</span>
      </button>
    {/if}
  </header>
  {#if why || item.last_step}
    <div class="about">
      {#if why}<p class:guarded={file.file.protected}>{why}</p>{/if}
      {#if item.last_step}
        <div class="seg" role="group" aria-label="Changes shown">
          <button type="button" aria-pressed={!lastStep} onclick={() => (lastStep = false)}>All changes</button>
          <button type="button" aria-pressed={lastStep} onclick={() => (lastStep = true)}>Last step</button>
        </div>
      {/if}
    </div>
  {/if}
  {#if item.can_undo_discard && deciding}
    <p class="about">
      <button type="button" class="btn sm" aria-disabled={busy} onclick={() => !busy && void review.inbox.undoDiscard(item.id)}
        >Put back the last discarded part</button
      >
    </p>
  {/if}
  <div class="diff" {@attach watchView}>
    {#if shape}
      <CopyFile {transport} id={item.id} path={file.file.path} {shape} version={inbox.changes} />
    {:else if shown?.error}
      <p class="error" role="alert">Could not load the diff of {file.file.path}: {shown.error}</p>
    {:else if !shown || shown.patch === null}
      <p class="empty">Loading the diff…</p>
    {:else if shown.patch === ""}
      <p class="empty">{lastStep ? "Not changed in the last step." : `No textual changes in ${file.file.path}.`}</p>
    {:else if movedFrom(shown.patch) !== null}
      <p class="empty">Moved from {movedFrom(shown.patch)}, nothing inside changed.</p>
    {:else if deciding}
      <HunkDiff
        patch={shown.patch}
        path={file.file.path}
        discard={discardable}
        {busy}
        kept={inbox.keptIn(item.id, file.file.path)}
        comments={review.commentsOn(item, file.file.path)}
        onkeep={(part) => inbox.toggleKept(item.id, file.file.path, part)}
        ondiscard={(hunk) => void review.discardPart(item, file.file.path, hunk)}
        oncomment={(c) => review.comment(item, c)}
        onuncomment={(c) => review.uncomment(item, c)}
        stepOf={(part) => stepOf(part, steps)}
      />
    {:else}
      <PatchView text={shown.patch} alone />
    {/if}
  </div>
</article>

<style>
  .file {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  header {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--gap-ctl);
    padding: var(--sp-3) var(--pad-panel);
    background: var(--s2);
    border-bottom: 1px solid var(--separator);
  }
  /* In a stream the files follow one another on the side's own sheet: a line between them, no band (owner, 2026-12-06). */
  header.flat {
    padding-bottom: 0;
    background: var(--s1);
    border-top: 1px solid var(--separator);
    border-bottom: 0;
  }
  /* In a narrow side the buttons go to a line of their own before the name is cut short. */
  .title {
    display: flex;
    flex: 1 1 14em;
    flex-direction: column;
    min-width: 0;
  }
  h3 {
    display: flex;
    min-width: 0;
    margin: 0;
    font-family: var(--mono);
    font-size: var(--fs-ui);
    font-weight: 500;
  }
  .where {
    display: flex;
    min-width: 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  /* Both words take the same cell, so the button never changes width. */
  .mark {
    display: inline-grid;
  }
  .mark > span {
    display: inline-flex;
    grid-area: 1 / 1;
    align-items: center;
    justify-content: center;
    gap: var(--sp-1);
    visibility: hidden;
  }
  .mark > span.shown {
    visibility: visible;
  }
  .about {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--gap-ctl);
    margin: 0;
    padding: var(--sp-3) var(--pad-panel) 0;
  }
  .about p {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .about p.guarded {
    color: var(--text);
  }
  .diff {
    min-width: 0;
    padding: var(--sp-3) var(--pad-panel) var(--pad-panel);
  }
  /* The diff's cards stand on the same line as the file's name, --pad-panel from the edge. */
  .diff > :global([data-testid="hunk-diff"]) {
    padding-inline: 0;
  }
  .empty,
  .error {
    margin: 0;
    color: var(--text-2);
    font: var(--t-small);
  }
  .error {
    color: var(--danger);
  }
</style>
