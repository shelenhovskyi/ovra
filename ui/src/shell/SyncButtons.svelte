<script lang="ts">
// "2 to get" and "1 to upload" beside the branch in the top bar: the
// commits the branch and its upstream do not share, as words, and the way
// to settle them right there (owner 2026-12-09: a bare "↑ 1" that only
// opened Git said nothing). Getting is a fast-forward, so it runs at once.
// Uploading leaves this computer, so its press first shows what goes, with
// one Upload button. When both sides have new commits neither works
// (`git.pull` only fast-forwards, `git.push` is refused): either press says
// so and leads to Git. A failure shows in the same place, with a way to Git.
import { showCode } from "../code/show";
import { message, sentence } from "../git/model.svelte";
import { announce } from "../kit/announce.svelte";
import Cut from "../kit/Cut.svelte";
import Popover from "../kit/Popover.svelte";
import type { CommitInfo, ProjectId } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "./context";
import Icon from "./Icon.svelte";

let {
  project,
  upstream,
  ahead,
  behind,
  onsynced,
}: {
  project: ProjectId;
  upstream: string;
  ahead: number;
  behind: number;
  /** A get or an upload went through: read the status again. */
  onsynced: () => void;
} = $props();
const { transport, workspace } = useOvra();

/** The commits listed by name before "and N more". */
const SHOWN = 5;

let opened = $state(false);
let place = $state("");
let outgoing = $state.raw<CommitInfo[] | null>(null);
let syncing = $state<"pull" | "push" | null>(null);
let error = $state("");
let uploadButton = $state<HTMLElement>();
let getButton = $state<HTMLElement>();
let around = $state<HTMLElement>();

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const commits = (n: number) => plural(n, "commit");
/** Both sides have new commits: they need combining before anything can go. */
const diverged = $derived(ahead > 0 && behind > 0);

function why(err: unknown): string {
  if (syncing === "push" && err instanceof CoreError && err.code === "conflict")
    return `${upstream} has commits this branch lacks. Get them first.`;
  return sentence(message(err));
}

/** Fixed under the button, kept inside the window: the bar clips what lies in it. */
function placeUnder(): void {
  const at = (uploadButton ?? getButton)?.getBoundingClientRect();
  const width = 320;
  const left = Math.max(8, Math.min(at?.left ?? 8, window.innerWidth - width - 8));
  place = at ? `position: fixed; top: ${at.bottom + 4}px; left: ${left}px; z-index: 100; width: ${width}px;` : "";
}

async function toggle(): Promise<void> {
  if (opened) {
    close();
    return;
  }
  placeUnder();
  error = "";
  outgoing = null;
  opened = true;
  try {
    // Newest first: the branch's own commits on top of its upstream lead HEAD's log.
    const reply = await transport.call({ method: "git.log", params: { project, limit: Math.min(ahead, SHOWN) } });
    outgoing = reply.data.commits;
  } catch {
    outgoing = [];
  }
}

function close(): void {
  opened = false;
}

async function sync(what: "pull" | "push"): Promise<void> {
  if (syncing) return;
  syncing = what;
  error = "";
  const n = what === "pull" ? behind : ahead;
  try {
    await transport.call({ method: what === "pull" ? "git.pull" : "git.push", params: { project } });
    announce(what === "pull" ? `Got ${commits(n)}.` : `Uploaded ${commits(n)} to ${upstream}.`);
    if (what === "push") close();
    onsynced();
  } catch (err) {
    error = what === "pull" ? `Could not get the commits. ${why(err)}` : `Could not upload. ${why(err)}`;
    // Refused for commits the upstream has: learn them, so "to get" shows.
    if (what === "push" && err instanceof CoreError && err.code === "conflict")
      void transport.call({ method: "git.fetch", params: { project } }).then(onsynced, () => {});
    // A get that failed says why where the upload would be shown.
    if (!opened) {
      placeUnder();
      opened = true;
    }
  } finally {
    syncing = null;
  }
}

function openGit(): void {
  close();
  showCode(workspace, "git");
}
</script>

<div class="sync" bind:this={around}>
  {#if behind > 0}
    <button
      type="button"
      class="count tip"
      data-testid="top-behind"
      data-tip={`Get ${plural(behind, "new commit")} from ${upstream}`}
      aria-busy={syncing === "pull"}
      aria-haspopup={diverged ? "dialog" : undefined}
      bind:this={getButton}
      onclick={() => void (diverged ? toggle() : sync("pull"))}
      ><Icon name="download" small />{syncing === "pull" ? "Getting…" : behind}<span class="word">{syncing === "pull" ? "" : " to get"}</span></button
    >
  {/if}
  {#if ahead > 0}
    <button
      type="button"
      class="count tip"
      class:open={opened}
      data-testid="top-ahead"
      data-tip={`${plural(ahead, "commit")} only on this computer`}
      aria-label={`${plural(ahead, "commit")} to upload to ${upstream}`}
      aria-haspopup="dialog"
      aria-expanded={opened}
      bind:this={uploadButton}
      onclick={() => void toggle()}><Icon name="upload" small />{ahead}<span class="word">{" to upload"}</span></button
    >
  {/if}
  {#if opened}
    <div style={place}>
      <Popover label={ahead > 0 ? "Upload commits" : "Get commits"} modal={false} {around} onclose={close}>
        <div class="box" data-testid="top-sync">
          {#if ahead > 0}
            <p class="head">{commits(ahead)} to upload to <span class="mono">{upstream}</span></p>
            {#if outgoing && outgoing.length > 0}
              <ul data-testid="top-sync-commits">
                {#each outgoing as commit (commit.id)}
                  <li><Cut text={commit.summary || commit.id.slice(0, 7)} /></li>
                {/each}
                {#if ahead > outgoing.length}<li class="more">and {ahead - outgoing.length} more</li>{/if}
              </ul>
            {/if}
          {/if}
          {#if diverged}
            <p class="head" data-testid="top-sync-diverged">
              <span class="mono">{upstream}</span> has {plural(behind, "new commit")} too. Combine the two in Git first.
            </p>
          {/if}
          {#if error}
            <p class="error" role="alert" data-testid="top-sync-error">{error}</p>
          {/if}
          <div class="buttons">
            {#if diverged}
              <button type="button" class="btn primary sm" onclick={openGit}>Open Git</button>
            {:else if error}
              <button type="button" class="btn quiet sm" onclick={openGit}>Open Git</button>
            {/if}
            {#if behind > 0 && !diverged}
              <button type="button" class="btn primary sm" aria-busy={syncing === "pull"} onclick={() => void sync("pull")}
                >{syncing === "pull" ? "Getting…" : "Try again"}</button
              >
            {:else if ahead > 0 && !diverged}
              <button
                type="button"
                class="btn primary sm"
                data-testid="top-upload"
                aria-busy={syncing === "push"}
                onclick={() => void sync("push")}
                ><Icon name="upload" small />{syncing === "push" ? "Uploading…" : "Upload"}</button
              >
            {/if}
          </div>
        </div>
      </Popover>
    </div>
  {/if}
</div>

<style>
  .sync {
    display: contents;
  }
  .count {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: var(--sp-1);
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    font: inherit;
    font-size: var(--fs-ui);
    font-variant-numeric: tabular-nums;
    color: var(--text-2);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
    white-space: pre;
  }
  .count:hover,
  .count.open {
    color: var(--text);
    background: var(--s3);
  }
  .box {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    padding: var(--sp-1) var(--sp-2);
  }
  .head,
  .error {
    margin: 0;
    font: var(--t-small);
  }
  .mono {
    font-family: var(--mono);
  }
  .error {
    color: var(--danger);
  }
  ul {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    margin: 0;
    padding: 0;
    list-style: none;
    font: var(--t-small);
  }
  li {
    display: flex;
    min-width: 0;
  }
  .more {
    color: var(--text-2);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
</style>
