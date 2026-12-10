<script lang="ts">
// What the branch in the top bar has not done yet, one sentence a row, each
// with the one button that settles it (owner 2026-12-10, variant B): files
// changed and not committed (Commit… opens Git), commits to push (the press
// shows what goes, Push sends it) and commits to pull (Pull, a fast-forward).
// When both sides have new commits neither works (`git.pull` only
// fast-forwards, `git.push` is refused): the rows say so and lead to Git. A
// failure shows here too, with a way to Git. The last row switches branch.
import { showCode } from "../code/show";
import { message, sentence } from "../git/model.svelte";
import { announce } from "../kit/announce.svelte";
import Cut from "../kit/Cut.svelte";
import Popover from "../kit/Popover.svelte";
import type { CommitInfo, ProjectId } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "./context";

let {
  project,
  upstream,
  changes,
  ahead,
  behind,
  place,
  around,
  onclose,
  onswitch,
  onsynced,
}: {
  project: ProjectId;
  upstream: string | null;
  changes: number;
  ahead: number;
  behind: number;
  /** Where it lies: fixed under the branch, as the bar clips what lies in it. */
  place: string;
  around?: HTMLElement;
  onclose: () => void;
  /** Switch branch: close this and open the branch menu. */
  onswitch: () => void;
  /** A pull or a push went through: read the status again. */
  onsynced: () => void;
} = $props();
const { transport, workspace } = useOvra();

/** The commits listed by name before "and N more". */
const SHOWN = 5;
let outgoing = $state.raw<CommitInfo[]>([]);
let syncing = $state<"pull" | "push" | null>(null);
let error = $state("");

const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const commits = (n: number) => plural(n, "commit");
/** Both sides have new commits: they need combining before anything can go. */
const diverged = $derived(ahead > 0 && behind > 0);

$effect(() => {
  if (ahead === 0) return;
  // Newest first: the branch's own commits on top of its upstream lead HEAD's log.
  transport
    .call({ method: "git.log", params: { project, limit: Math.min(ahead, SHOWN) } })
    .then((reply) => (outgoing = reply.data.commits))
    .catch(() => (outgoing = []));
});

function why(err: unknown): string {
  if (syncing === "push" && err instanceof CoreError && err.code === "conflict")
    return `${upstream} has commits this branch lacks. Pull them first.`;
  return sentence(message(err));
}

async function sync(what: "pull" | "push"): Promise<void> {
  if (syncing) return;
  syncing = what;
  error = "";
  const n = what === "pull" ? behind : ahead;
  try {
    await transport.call({ method: what === "pull" ? "git.pull" : "git.push", params: { project } });
    announce(what === "pull" ? `Pulled ${commits(n)}.` : `Pushed ${commits(n)} to ${upstream}.`);
    onsynced();
  } catch (err) {
    error = what === "pull" ? `Could not pull. ${why(err)}` : `Could not push. ${why(err)}`;
    // Refused for commits the upstream has: learn them, so "to pull" shows.
    if (what === "push" && err instanceof CoreError && err.code === "conflict")
      void transport.call({ method: "git.fetch", params: { project } }).then(onsynced, () => {});
  } finally {
    syncing = null;
  }
}

function openGit(): void {
  onclose();
  showCode(workspace, "git");
}
</script>

<div style={place}>
  <Popover label="Branch" modal={false} {around} onclose={onclose}>
    <div class="box" data-testid="top-sync">
      {#if changes > 0}
        <div class="row">
          <p>{plural(changes, "file")} changed, not committed</p>
          <button type="button" class="btn sm" data-testid="top-commit" onclick={openGit}>Commit…</button>
        </div>
      {/if}
      {#if diverged}
        <div class="row">
          <p data-testid="top-sync-diverged">
            {commits(ahead)} to push, and <span class="mono">{upstream}</span> has {plural(behind, "new commit")} too. Combine the two
            in Git first.
          </p>
          <button type="button" class="btn primary sm" onclick={openGit}>Open Git</button>
        </div>
      {:else if ahead > 0}
        <div class="row">
          <div class="what">
            <p>{commits(ahead)} not pushed to <span class="mono">{upstream}</span></p>
            {#if outgoing.length > 0}
              <ul data-testid="top-sync-commits">
                {#each outgoing as commit (commit.id)}
                  <li><Cut text={commit.summary || commit.id.slice(0, 7)} /></li>
                {/each}
                {#if ahead > outgoing.length}<li class="more">and {ahead - outgoing.length} more</li>{/if}
              </ul>
            {/if}
          </div>
          <button
            type="button"
            class="btn primary sm"
            data-testid="top-push"
            aria-busy={syncing === "push"}
            onclick={() => void sync("push")}>{syncing === "push" ? "Pushing…" : "Push"}</button
          >
        </div>
      {:else if behind > 0}
        <div class="row">
          <p>{plural(behind, "new commit")} on <span class="mono">{upstream}</span></p>
          <button
            type="button"
            class="btn primary sm"
            data-testid="top-pull"
            aria-busy={syncing === "pull"}
            onclick={() => void sync("pull")}>{syncing === "pull" ? "Pulling…" : "Pull"}</button
          >
        </div>
      {/if}
      {#if error}
        <div class="row">
          <p class="error" role="alert" data-testid="top-sync-error">{error}</p>
          <button type="button" class="btn quiet sm" onclick={openGit}>Open Git</button>
        </div>
      {/if}
      <button type="button" class="switch" data-testid="top-switch" onclick={onswitch}>Switch branch…</button>
    </div>
  </Popover>
</div>

<style>
  .box {
    display: flex;
    flex-direction: column;
    padding: var(--sp-1);
  }
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-3);
    padding: var(--sp-2);
  }
  .row + .row,
  .row + .switch {
    border-top: 1px solid var(--separator);
  }
  .row > p,
  .what {
    flex: 1;
    min-width: 0;
  }
  p {
    margin: 0;
    font-size: var(--fs-ui);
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
    gap: 2px;
    margin: var(--sp-1) 0 0;
    padding: 0;
    list-style: none;
    font: var(--t-small);
    color: var(--text-2);
  }
  li {
    display: flex;
    min-width: 0;
  }
  .switch {
    height: var(--ctl-sm);
    margin-top: var(--sp-1);
    padding: 0 var(--sp-2);
    font: inherit;
    font-size: var(--fs-ui);
    text-align: left;
    color: var(--text);
    background: none;
    border: 0;
    border-radius: var(--r-control);
    cursor: pointer;
  }
  .switch:hover {
    background: var(--s3);
  }
</style>
