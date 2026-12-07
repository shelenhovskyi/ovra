<script lang="ts">
// Where the time of a task's profiled runs went (`profile_run`,
// docs/specs/profiler.md): one icicle per run, callers on top. Pressing a
// bar shows only its calls; Whole run goes back. Frame names come from the
// profiled program: shown as text, never acted on.
import type { Profile, SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { bars, callTree, type FlameNode, shareText } from "./flame";

const { session }: { session: SessionId } = $props();
const { transport } = useOvra();

let profiles = $state<Profile[]>([]);
let picked = $state<string | null>(null);
let focus = $state<FlameNode | null>(null);

$effect(() => {
  const of = session;
  profiles = [];
  const read = () =>
    transport
      .call({ method: "profiles.list", params: { session: of } })
      .then(({ data }) => {
        if (of === session) profiles = data.profiles;
      })
      // An older core: nothing to show.
      .catch(() => undefined);
  void read();
  return transport.onEvent((event) => {
    if (event.type === "profiles.changed") void read();
  });
});

const profile = $derived(profiles.find((p) => p.id === picked) ?? profiles[0] ?? null);
const tree = $derived(profile ? callTree(profile.stacks) : null);
$effect(() => {
  void tree;
  focus = null;
});
const shown = $derived(focus ?? tree);
const laid = $derived(shown ? bars(shown) : []);
const rows = $derived(laid.reduce((n, b) => Math.max(n, b.depth + 1), 0));
</script>

{#if profile && tree}
  <section class="flame" data-testid="flame" aria-label="Where the time went">
    <div class="head">
      {#if profiles.length > 1}
        <select
          aria-label="Profiled run"
          value={profile.id}
          onchange={(e) => (picked = e.currentTarget.value)}
        >
          {#each profiles as p (p.id)}<option value={p.id}>{p.description}</option>{/each}
        </select>
      {:else}
        <span class="title" title={profile.description}>{profile.description}</span>
      {/if}
      {#if focus}
        <button type="button" class="btn sm" onclick={() => (focus = null)}>Whole run</button>
      {/if}
    </div>
    <div class="bars" style:height="calc({rows} * var(--flame-row))">
      {#each laid as b (b)}
        <button
          type="button"
          class="bar"
          data-testid="flame-bar"
          style:left="{b.x * 100}%"
          style:width="{b.w * 100}%"
          style:top="calc({b.depth} * var(--flame-row))"
          title="{b.node.name}: {shareText(b.node.total, tree.total)} of the run ({profile.profiler})"
          onclick={() => (focus = b.node)}>{b.node.name}</button
        >
      {/each}
    </div>
  </section>
{/if}

<style>
  .flame {
    --flame-row: 20px;
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  .head {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    font: var(--t-small);
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    color: var(--text-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  select {
    flex: 1;
    min-width: 0;
  }
  .bars {
    position: relative;
    overflow: hidden;
  }
  .bar {
    position: absolute;
    height: calc(var(--flame-row) - 2px);
    padding: 0 var(--sp-1);
    overflow: hidden;
    color: var(--text);
    font: var(--t-caption);
    white-space: nowrap;
    text-align: left;
    text-overflow: ellipsis;
    background: var(--accent-soft);
    border: 0;
    border-right: 1px solid var(--bg, transparent);
    border-radius: 2px;
  }
  .bar:hover {
    background: color-mix(in srgb, var(--accent) 30%, transparent);
  }
</style>
