<script lang="ts">
// The pull request a task lands as (docs/specs/pr-first.md, P6), above its
// dock: the link, what it waits for, Merge once it is ready, and what waits
// on it for the person: comments Ovra did not pass to the agent (authors
// who may not push, or the agent was out of reach), each sent by one
// press, and the agent's replies, each posted as the person by one press
// with the words shown here. Comments are anyone's words: plain text only.
import { isWebUrl } from "../inbox/pull-request";
import type { PrComment, PrReplyDraft, TaskPullRequest } from "../lib/protocol";
import { useOvra } from "../shell/context";
import type { OpenTask } from "./open-task.svelte";

let { task }: { task: OpenTask } = $props();

const { transport } = useOvra();

/** How much of a comment or reply the line shows; the whole is its tooltip. */
const SHORT = 160;

let pr = $state<TaskPullRequest | null>(null);
let busy = $state(false);
let error = $state<string | null>(null);
/** The newest load wins: an older answer never overwrites a newer one. */
let asked = 0;

const id = $derived(task.board);

async function load(which: string | null): Promise<void> {
  const mine = ++asked;
  if (!which) {
    pr = null;
    return;
  }
  try {
    const { data } = await transport.call({ method: "pr.task", params: { task: which } });
    if (mine === asked) pr = data;
  } catch {
    if (mine === asked) pr = null;
  }
}

$effect(() => {
  void load(id);
});

$effect(() =>
  transport.onEvent((event) => {
    if (event.type === "pr.changed") void load(id);
  }),
);

const word = $derived.by(() => {
  if (!pr) return "";
  if (pr.merged) return "Merged";
  if (pr.queued) return "Merges once its checks pass";
  return pr.ready ? "Ready to merge" : "Draft while the task works";
});
const canMerge = $derived(!!pr && pr.ready && !pr.merged && !pr.queued);

function short(text: string): string {
  const flat = text.replace(/\s+/g, " ").trim();
  return flat.length > SHORT ? `${flat.slice(0, SHORT - 1)}…` : flat;
}

async function act(run: (task: string) => Promise<unknown>): Promise<void> {
  if (busy || !id) return;
  busy = true;
  error = null;
  try {
    await run(id);
  } catch (err) {
    error = err instanceof Error ? err.message : String(err);
  } finally {
    busy = false;
    void load(id);
  }
}

function merge(): void {
  const head = pr?.pull_request.pushed;
  if (!head) return;
  void act((t) => transport.call({ method: "pr.merge", params: { task: t, head } }));
}

function send(comment: PrComment): void {
  void act((t) => transport.call({ method: "pr.send_comments", params: { task: t, ids: [comment.id] } }));
}

function post(reply: PrReplyDraft): void {
  const { comment, body } = reply;
  void act((t) => transport.call({ method: "pr.post_reply", params: { task: t, comment, body } }));
}

/** Pages open in the system browser through the core, never in this window. */
function openPage(event: MouseEvent, url: string): void {
  event.preventDefault();
  transport.call({ method: "open.url", params: { url } }).catch((err: unknown) => {
    error = `Could not open ${url}: ${err instanceof Error ? err.message : String(err)}`;
  });
}
</script>

{#if pr}
  {@const url = pr.pull_request.url}
  <div class="pr" data-testid="task-pr" role="group" aria-label="Pull request">
    <div class="row">
      <span class="text">
        {#if isWebUrl(url)}<a href={url} onclick={(e) => openPage(e, url)}>#{pr.pull_request.number}</a
          >{:else}#{pr.pull_request.number}{/if}
        {word}
      </span>
      {#if canMerge}
        <button type="button" class="btn primary sm" disabled={busy} onclick={merge}>Merge</button>
      {/if}
    </div>
    {#each pr.held_comments as comment (comment.id)}
      <div class="row" data-testid="task-pr-comment">
        <span class="text" title={comment.body}><span class="who">{comment.author || "Someone"}:</span> {short(comment.body)}</span>
        <button type="button" class="btn quiet sm" disabled={busy} onclick={() => send(comment)}>Send to the agent</button>
      </div>
    {/each}
    {#each pr.reply_drafts as reply (reply.comment)}
      <div class="row" data-testid="task-pr-reply">
        <span class="text" title={reply.body}><span class="who">Reply:</span> {short(reply.body)}</span>
        <button type="button" class="btn sm" disabled={busy} onclick={() => post(reply)}>Post</button>
      </div>
    {/each}
    {#if error}<span class="error" role="alert">{error}</span>{/if}
  </div>
{/if}

<style>
  .pr {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding: var(--sp-2) var(--sp-3);
    color: var(--text-2);
    font: var(--t-small);
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--btn-gap);
  }
  .text {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .who {
    color: var(--text);
  }
  a {
    color: var(--accent);
  }
  .error {
    color: var(--danger);
  }
</style>
