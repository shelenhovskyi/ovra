<script lang="ts">
// Settings > Trust: whether the open project's own Claude settings load,
// and the full list of what they bring (hooks, rules, skills, ...). Trusting
// stays on the trust card in the Agents column ("Check and trust…"), where
// Trust sits under the same list, armed after a moment; Stop trusting is
// here too, since "Got it" takes the trusted card off the Tasks screen.
import { tick, untrack } from "svelte";
import { changes, groups, KIND_LABELS, runsCode, summary, touchesConfig } from "../agents/setup/texts";
import { trustSeen } from "../agents/setup/trust-seen.svelte";
import { listCommands } from "../keys/commands";
import type { ProjectConfigReview } from "../lib/protocol";
import { CoreError } from "../lib/transport";
import { useOvra } from "../shell/context";
import { settingsWindow } from "./window.svelte";

const { transport, workspace } = useOvra();

let review = $state<ProjectConfigReview | null>(null);
let error = $state<string | null>(null);
let busy = $state(false);
/** Stop trusting failed: said beside the button, the list stays. */
let stopError = $state<string | null>(null);
// Answers can come back out of order: only the latest request's counts.
let latest = 0;
/** The project whose list `review` holds. */
let shownFor: string | null = null;

const project = $derived(workspace.project);
const items = $derived(review?.current.items ?? []);
const changed = $derived(
  project?.trusted === true && review !== null && review.trusted?.fingerprint !== review.current.fingerprint,
);
const standing = $derived(
  !review
    ? null
    : changed
      ? "Changed since you trusted them: Claude runs without them until you trust the changes."
      : project?.trusted
        ? "Trusted: Claude uses them. If they change, Ovra asks again."
        : items.length === 0
          ? "None: this project brings no Claude settings of its own."
          : "Not trusted: Claude runs with your own settings only.",
);
const listed = $derived(
  groups(
    changed && review?.trusted
      ? changes(review.trusted, review.current).map((c) => ({
          path: c.path,
          kind: c.kind,
          rows: [
            ...c.added.map((text) => ({ text: `+ ${text}` })),
            ...c.removed.map((text) => ({ text: `− ${text}` })),
          ],
        }))
      : items.map((item) => ({ path: item.path, kind: item.kind, rows: item.entries.map((text) => ({ text })) })),
  ),
);

// Another project's list never shows under this one, not even for a moment.
$effect(() => {
  const id = project?.id ?? null;
  void project?.trusted;
  untrack(() => {
    if (id !== shownFor) {
      shownFor = id;
      review = null;
      error = null;
    }
    if (id) void load(id);
  });
});

// Re-read when the trust card does: a session starts, a review was decided,
// or files under .claude/ changed.
$effect(() =>
  transport.onEvent((event) => {
    const id = project?.id;
    const matters =
      (event.type === "agents.status" && event.data.status.state === "starting") ||
      event.type === "review.changed" ||
      (event.type === "fs.changed" && touchesConfig(event.data.paths));
    if (matters && id && event.data.project === id) void load(id);
  }),
);

async function load(id: string): Promise<void> {
  const request = ++latest;
  try {
    const answer = await transport.call({ method: "agents.project_config", params: { project: id } });
    if (request === latest && workspace.project?.id === id) {
      review = answer.data;
      error = null;
    }
  } catch (err) {
    if (request === latest) error = err instanceof CoreError ? err.error.message : String(err);
  }
}

/** Takes trust back: the project's own settings stop loading for new tasks. */
async function stopTrusting(): Promise<void> {
  const id = project?.id;
  if (!id || busy) return;
  busy = true;
  stopError = null;
  try {
    const updated = await transport.call({ method: "projects.trust", params: { id, trusted: false } });
    if (workspace.project?.id === id) workspace.project = updated.data;
    trustSeen.forget(id);
  } catch (err) {
    stopError = err instanceof CoreError ? err.error.message : String(err);
  } finally {
    busy = false;
  }
}

async function reviewAndTrust(): Promise<void> {
  const run = (id: string) =>
    listCommands()
      .find((c) => c.id === id)
      ?.run();
  // The card sits under Settings: Settings gives way to it.
  settingsWindow.close(false);
  // The trust card lives in the Agents panel: from Code without its column, Tasks shows it.
  if (document.querySelector("[data-testid=agents][data-hidden]")) await run("view.switch");
  await tick();
  await run("projects.review_trust");
}
</script>

<div class="trust" data-testid="trust-settings">
  {#if error}
    <p class="error" role="alert">Could not read the project's Claude settings: {error}</p>
  {:else if !review}
    <p class="muted">Reading the project's settings…</p>
  {:else}
    <p class:warn={changed} data-testid="trust-state">{standing}</p>
    {#if items.length > 0}
      <p class="muted">{summary(items)}</p>
      {#if !project?.trusted || changed}
        <button type="button" class="btn" onclick={() => void reviewAndTrust()}>Check and trust…</button>
      {/if}
      {#if project?.trusted}
        <button type="button" class="btn danger" disabled={busy} onclick={() => void stopTrusting()}>Stop trusting</button>
      {/if}
      {#if stopError}
        <p class="error" role="alert">{stopError}</p>
      {/if}
      {#each listed as group (group.kind)}
        <section aria-label={KIND_LABELS[group.kind]}>
          <h3 class:warn={runsCode(group.kind) || group.kind === "broad_allow_rules"}>{KIND_LABELS[group.kind]}</h3>
          {#each group.files as file (file.path)}
            <p class="file"><code>{file.path}</code></p>
            <ul>
              {#each file.rows as row, i (i)}
                <li><code>{row.text}</code></li>
              {/each}
            </ul>
          {/each}
        </section>
      {/each}
    {/if}
  {/if}
</div>

<style>
  .trust {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-width: 560px;
  }
  p {
    margin: 0;
  }
  .muted {
    font: var(--t-small);
    color: var(--text-2);
  }
  .warn {
    color: var(--warn);
  }
  .error {
    color: var(--danger);
  }
  h3 {
    margin: var(--sp-3) 0 var(--sp-1);
    font: var(--t-headline);
  }
  .file {
    font: var(--t-small);
    color: var(--text-2);
  }
  ul {
    margin: 2px 0 var(--sp-2);
    padding-left: var(--sp-4);
  }
  code {
    font: 13px / 18px var(--mono);
    overflow-wrap: anywhere;
  }
  .btn {
    align-self: flex-start;
  }
</style>
