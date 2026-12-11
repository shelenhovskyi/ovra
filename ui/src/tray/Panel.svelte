<script lang="ts">
// The menu-bar icon's panel (owner picked variant A, 2026-12-08): what waits
// with its answers right here (Deny and Allow for a task's one approval, a
// question's options), the tasks at work by project, and a box that tells a
// project's Coordinator without opening the window. Everything it shows is
// the window's last word, through the app; every press goes back to the app,
// which checks it against what was shown (`app/src/tray_panel.rs`).

import { untrack } from "svelte";
import { ARM_MS } from "../approvals/queue.svelte";
import StatusGlyph from "../kit/StatusGlyph.svelte";
import { withoutSecrets } from "../kit/secrets";
import type { GlyphKind } from "../kit/status";
import type { TaskKind } from "../lib/protocol";
import type { Attention, AttentionTask } from "../lib/transport";
import KindIcon from "../list/KindIcon.svelte";
import { KINDS } from "../list/kinds";
import Icon from "../shell/Icon.svelte";
import type { TrayBridge } from "./bridge";

let { bridge }: { bridge: TrayBridge } = $props();

let attention = $state<Attention | null>(null);
$effect(() => bridge.onAttention((a) => (attention = a)));

const tasks = $derived(attention?.tasks ?? []);
const waiting = $derived(tasks.filter((t) => t.state === "needs"));
/** The rest by project, each project's work before its results, in the window's order. */
const groups = $derived.by(() => {
  const out = new Map<string, AttentionTask[]>();
  const rest = tasks.filter((t) => t.state !== "needs");
  rest.sort((a, b) => Number(a.state === "review") - Number(b.state === "review"));
  for (const task of rest) out.set(task.project, [...(out.get(task.project) ?? []), task]);
  return [...out];
});
const projects = $derived(attention?.projects ?? []);

/** Rows answered here: "Sent" while the window still lists them, until the panel opens again. */
let answered = $state<string[]>([]);
const waitingKeys = $derived(waiting.map((t) => t.key).join("\n"));
$effect(() => {
  const listed = new Set(waitingKeys.split("\n"));
  const kept = untrack(() => answered).filter((key) => listed.has(key));
  if (kept.length !== untrack(() => answered).length) answered = kept;
});

// Answers count only a moment after the panel opened and after what waits
// last changed: a quick second click on the icon, or a card that moved
// under the pointer, never answers (as Needs you and the approval box do).
let armed = $state(false);
let timer: ReturnType<typeof setTimeout> | undefined;
function rearm(): void {
  clearTimeout(timer);
  armed = false;
  timer = setTimeout(() => (armed = true), ARM_MS);
}
$effect(() => {
  void waitingKeys;
  untrack(rearm);
});
$effect(() =>
  bridge.onShown(() => {
    answered = [];
    rearm();
  }),
);
// Hidden: nothing counts until it opens again and a moment passes.
$effect(() => {
  const hidden = () => {
    if (document.visibilityState === "hidden") rearm();
  };
  document.addEventListener("visibilitychange", hidden);
  return () => {
    document.removeEventListener("visibilitychange", hidden);
    clearTimeout(timer);
  };
});

function send(pick: Parameters<TrayBridge["pick"]>[0]): void {
  void bridge.pick(pick).catch(() => {});
}

function answer(task: AttentionTask, allow: boolean): void {
  if (!armed) return;
  answered = [...answered, task.key];
  send({ pick: "answer", key: task.key, allow });
}

function reply(task: AttentionTask, text: string): void {
  if (!armed) return;
  answered = [...answered, task.key];
  send({ pick: "reply", key: task.key, text });
}

let text = $state("");
let chosen = $state("");
const project = $derived(projects.some((p) => p.id === chosen) ? chosen : attention?.current || projects[0]?.id || "");

function tell(event: SubmitEvent): void {
  event.preventDefault();
  if (!text.trim() || !project) return;
  send({ pick: "tell", project, text });
  text = "";
}

let more = $state(false);

function glyph(task: AttentionTask): GlyphKind {
  return task.state === "needs" ? "needs-you" : task.state === "review" ? "ready" : "working";
}

function kindOf(task: AttentionTask): TaskKind | null {
  return task.kind && task.kind in KINDS ? task.kind : null;
}

// The app sizes the window to the page.
let pop = $state<HTMLElement>();
$effect(() => {
  const el = pop;
  if (!el || typeof ResizeObserver === "undefined") return;
  let sent = 0;
  const observer = new ResizeObserver(() => {
    const height = Math.ceil(el.getBoundingClientRect().height);
    if (height === sent) return;
    sent = height;
    send({ pick: "size", height });
  });
  observer.observe(el);
  return () => observer.disconnect();
});

function onkeydown(event: KeyboardEvent): void {
  if (event.code !== "Escape") return;
  if (more) more = false;
  else send({ pick: "close" });
}
</script>

<svelte:window {onkeydown} />

{#snippet mark(task: AttentionTask)}
  {@const kind = kindOf(task)}
  {#if kind}<KindIcon {kind} state={glyph(task)} />{:else}<StatusGlyph kind={glyph(task)} />{/if}
{/snippet}

<div class="pop" bind:this={pop} data-testid="tray-panel">
  {#if waiting.length}
    <section aria-labelledby="tray-needs">
      <h2 class="lab warm" id="tray-needs">Needs you · {waiting.length}</h2>
      {#each waiting as task (task.key)}
        {@const done = answered.includes(task.key)}
        <div class="card" data-testid="tray-need">
          <button type="button" class="head" onclick={() => send({ pick: "need", key: task.key })}>
            {@render mark(task)}
            <span class="text">
              <span class="title">{task.title}</span>
              {#if task.project || (!task.ask && !task.question && task.line)}
                <span class="sub">{[task.project, task.ask || task.question ? "" : task.line].filter(Boolean).join(" · ")}</span>
              {/if}
            </span>
          </button>
          {#if done}
            <p class="sent">Sent</p>
          {:else if task.ask}
            <div class="ask">
              <code class="cmd">{task.ask}</code>
              <span class="answers">
                <button type="button" class="btn sm" aria-disabled={!armed} onclick={() => answer(task, false)}
                  >Deny</button
                >
                <button
                  type="button"
                  class="btn sm primary"
                  aria-disabled={!armed}
                  onclick={() => answer(task, true)}>Allow</button
                >
              </span>
            </div>
          {:else if task.question}
            <div class="ask">
              <p class="q">{withoutSecrets(task.question.text)}</p>
              <span class="answers">
                {#each task.question.options as option, o (o)}
                  <button
                    type="button"
                    class="btn sm wrap"
                    class:primary={task.question.recommended === o}
                    aria-disabled={!armed}
                    onclick={() => reply(task, option)}>{option}</button
                  >
                {/each}
              </span>
            </div>
          {/if}
        </div>
      {/each}
    </section>
    {#if groups.length}<hr />{/if}
  {/if}

  {#each groups as [name, rows] (name)}
    <section aria-label={name || "Tasks"}>
      {#if name}<h2 class="lab">{name}</h2>{/if}
      {#each rows as task (task.key)}
        <button type="button" class="row" data-testid="tray-row" onclick={() => send({ pick: "need", key: task.key })}>
          {@render mark(task)}
          <span class="title">{task.title}</span>
          {#if task.line}<span class="end"
              >{#if task.state === "review"}<Icon name="eye" small />{/if}{task.line}</span
            >{/if}
        </button>
      {/each}
    </section>
  {/each}

  {#if !tasks.length}<p class="nothing">Nothing going on</p>{/if}

  <hr />
  {#if projects.length}
    <form class="msg-field bare tell" onsubmit={tell}>
      <textarea
        class="msg-text"
        rows="1"
        placeholder="Tell the Coordinator…"
        aria-label="Tell the Coordinator"
        data-testid="tray-tell"
        bind:value={text}
        onkeydown={(event) => {
          if (event.code === "Enter" && !event.shiftKey && !event.isComposing) {
            event.preventDefault();
            (event.currentTarget as HTMLTextAreaElement).form?.requestSubmit();
          }
        }}
      ></textarea>
      {#if projects.length > 1}
        <select class="which" aria-label="Project" bind:value={() => project, (v) => (chosen = v)}>
          {#each projects as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
        </select>
      {/if}
      <button type="submit" class="btn primary icon msg-send" aria-label="Send" aria-disabled={!text.trim()}
        ><Icon name="send" small /></button
      >
    </form>
  {/if}
  <div class="foot">
    <button type="button" class="btn quiet sm" onclick={() => send({ pick: "open" })}>Open Ovra</button>
    <span class="grow"></span>
    <button type="button" class="btn quiet icon" aria-label="Settings" title="Settings" onclick={() => send({ pick: "settings" })}
      ><Icon name="settings" small /></button
    >
    <button
      type="button"
      class="btn quiet icon"
      aria-label="More"
      title="More"
      aria-expanded={more}
      onclick={() => (more = !more)}><Icon name="more" small /></button
    >
    {#if more}
      <div class="more" role="menu">
        <button type="button" class="item" role="menuitem" onclick={() => send({ pick: "quit" })}>Quit Ovra</button>
      </div>
    {/if}
  </div>
</div>

<style>
  :global(html:has(body.tray)),
  :global(body.tray) {
    background: transparent;
    overflow: hidden;
  }
  .pop {
    --mark-ground: var(--menu);
    display: flex;
    flex-direction: column;
    max-height: 640px;
    overflow-y: auto;
    padding: var(--sp-1) 0 0;
    background: var(--menu);
    border-radius: 12px;
    font: var(--t-small);
    color: var(--text);
  }
  .lab {
    margin: 0;
    padding: var(--sp-3) var(--sp-4) var(--sp-1);
    font: var(--t-caption);
    font-weight: 600;
    color: var(--text-3);
  }
  .lab.warm {
    color: var(--warn);
  }
  hr {
    margin: var(--sp-1) var(--sp-3);
    border: 0;
    border-top: 1px solid var(--separator);
  }
  .card {
    margin: 0 var(--sp-1);
    padding: var(--sp-1) 0 var(--sp-2);
    border-radius: var(--r-md);
  }
  .head,
  .row {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    width: calc(100% - 2 * var(--sp-1));
    margin: 0 var(--sp-1);
    padding: var(--sp-1) var(--sp-2);
    font: inherit;
    color: inherit;
    text-align: start;
    background: none;
    border: 0;
    border-radius: var(--r-md);
    cursor: pointer;
  }
  .head {
    width: 100%;
    margin: 0;
    align-items: flex-start;
  }
  .head :global(.kind),
  .head :global(.glyph) {
    margin-top: 2px;
  }
  .row {
    min-height: 30px;
  }
  .head:hover,
  .row:hover {
    background: var(--sel);
  }
  .head:focus-visible,
  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .title {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .sub {
    color: var(--text-3);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .end {
    display: inline-flex;
    align-items: center;
    gap: var(--sp-1);
    flex: none;
    color: var(--text-3);
    white-space: nowrap;
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    /* Under the title, past the icon (8 + 16 + 8). */
    margin: var(--sp-1) var(--sp-2) 0 var(--sp-8);
  }
  .cmd {
    display: block;
    padding: var(--sp-1) var(--sp-2);
    font-family: var(--mono);
    font-size: 0.75rem;
    background: var(--seg-track);
    border-radius: var(--r-sm);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .q {
    margin: 0;
  }
  .answers {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--btn-gap);
  }
  .sent,
  .nothing {
    margin: 0;
    padding: var(--sp-1) var(--sp-4);
    color: var(--text-3);
  }
  .nothing {
    padding: var(--sp-4);
    text-align: center;
  }
  .tell {
    margin: var(--sp-1) var(--sp-2) 0;
    flex-wrap: nowrap;
    align-items: center;
  }
  .tell .msg-text {
    flex: 1 1 auto;
    max-height: 120px;
  }
  .which {
    flex: none;
    max-width: 110px;
    height: var(--ctl-sm);
    padding-block: 0;
    font: var(--t-caption);
    color: var(--text-2);
    background: var(--btn);
    border: 0;
    border-radius: var(--r-sm);
  }
  .foot {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--sp-1);
    padding: var(--sp-1) var(--sp-2) var(--sp-2);
  }
  .grow {
    flex: 1;
  }
  .more {
    position: absolute;
    right: var(--sp-2);
    bottom: calc(100% - var(--sp-1));
    padding: var(--sp-1);
    background: var(--menu);
    border: 1px solid var(--separator);
    border-radius: var(--r-md);
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.25);
  }
  .item {
    display: block;
    padding: var(--sp-1) var(--sp-3);
    font: inherit;
    color: var(--text);
    background: none;
    border: 0;
    border-radius: var(--r-sm);
  }
  .item:hover,
  .item:focus-visible {
    background: var(--sel-focus);
    outline: none;
  }
</style>
