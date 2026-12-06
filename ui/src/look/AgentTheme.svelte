<script lang="ts">
// "Make with an agent" at the top of Settings > Themes: a short conversation
// with a read-only agent that answers with a theme. Words, a pasted or
// dropped screenshot, or both. Its theme shows on the whole window at once;
// Keep makes it the person's own, Discard goes back.
import { pastedFiles } from "../agents/attach";
import type { ProjectId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { ThemeAgent } from "./agent-theme.svelte";

const { project }: { project: ProjectId } = $props();
const { transport } = useOvra();

// ThemesPane keys this component by project, so one agent serves one project.
// svelte-ignore state_referenced_locally
const agent = new ThemeAgent(transport, project);
$effect(() => () => agent.dispose());

let text = $state("");
let files = $state<File[]>([]);
let picker = $state<HTMLInputElement>();

function addFiles(list: File[]): void {
  const images = list.filter((f) => f.type.startsWith("image/"));
  if (images.length) files = [...files, ...images].slice(0, 3);
}

function send(event: SubmitEvent): void {
  event.preventDefault();
  void agent.send(text, files);
  text = "";
  files = [];
}
</script>

<section class="agent" aria-labelledby="theme-agent" data-testid="theme-agent">
  <h3 id="theme-agent">Make with an agent</h3>
  {#if agent.lines.length}
    <ol class="lines" aria-live="polite">
      {#each agent.lines as line, i (i)}
        <li class={line.who}>
          {line.text}{#if line.images}<span class="images">{line.images === 1 ? " + image" : ` + ${line.images} images`}</span>{/if}
        </li>
      {/each}
      {#if agent.phase === "working"}<li class="agent working">Making the theme…</li>{/if}
    </ol>
  {/if}
  {#if agent.error}<p class="error" role="alert">{agent.error}</p>{/if}
  {#if agent.phase === "ready" && agent.draft}
    <div class="draft" data-testid="theme-draft">
      <span
        ><strong>{agent.draft.name}</strong> is on the window now.{#if agent.fixed}
          {" "}Ovra fixed {agent.fixed === 1 ? "1 colour" : `${agent.fixed} colours`} for readability.{/if}</span
      >
      <span class="buttons">
        <button type="button" class="btn sm" onclick={() => agent.discard()} data-testid="discard-theme">Discard</button>
        <button type="button" class="btn sm primary" onclick={() => agent.keep()} data-testid="keep-theme">Keep</button>
      </span>
    </div>
  {/if}
  <form class="ask" onsubmit={send}>
    <textarea
      rows="2"
      bind:value={text}
      placeholder={agent.lines.length ? "Ask for a change" : "Describe a look, or paste a screenshot"}
      aria-label="Describe the theme"
      onpaste={(e) => addFiles(pastedFiles(e.clipboardData))}
      ondrop={(e) => {
        const dropped = pastedFiles(e.dataTransfer);
        if (dropped.length) {
          e.preventDefault();
          addFiles(dropped);
        }
      }}
      onkeydown={(e) => {
        if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
          e.preventDefault();
          e.currentTarget.form?.requestSubmit();
        }
      }}
      data-testid="theme-ask"
    ></textarea>
    <div class="row">
      <span class="files">
        {#each files as file, i (i)}
          <button type="button" class="chip" title="Remove" onclick={() => (files = files.filter((_, j) => j !== i))}
            >{file.name || "Screenshot"} ×</button
          >
        {/each}
        <button type="button" class="btn sm" onclick={() => picker?.click()}>Add image…</button>
        <input
          bind:this={picker}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          hidden
          onchange={(e) => addFiles([...(e.currentTarget.files ?? [])])}
        />
      </span>
      <button
        type="submit"
        class="btn sm primary"
        disabled={agent.phase === "working" || (!text.trim() && !files.length)}
        data-testid="theme-send">{agent.lines.length ? "Send" : "Make theme"}</button
      >
    </div>
  </form>
</section>

<style>
  .agent {
    margin-bottom: var(--sp-5);
  }
  h3 {
    margin: 0 0 var(--sp-2);
    font: var(--t-small);
    font-weight: 600;
    color: var(--text-2);
  }
  .lines {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    margin: 0 0 var(--sp-3);
    padding: 0;
    list-style: none;
  }
  .lines li {
    max-width: 85%;
    padding: var(--sp-2) var(--sp-3);
    white-space: pre-wrap;
    border-radius: var(--r-md);
  }
  .lines .you {
    align-self: flex-end;
    background: var(--accent-soft);
  }
  .lines .agent {
    align-self: flex-start;
    background: var(--s2);
  }
  .working {
    color: var(--text-2);
  }
  .images {
    color: var(--text-2);
  }
  .error {
    margin: 0 0 var(--sp-3);
    color: var(--danger);
  }
  .draft {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
    margin-bottom: var(--sp-3);
    padding: var(--sp-3) var(--sp-4);
    background: var(--accent-soft);
    border-radius: var(--r-md);
  }
  .buttons {
    display: flex;
    flex: none;
    gap: var(--btn-gap);
  }
  .ask {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
  }
  textarea {
    width: 100%;
    padding: var(--sp-2) var(--sp-3);
    font: inherit;
    color: var(--text);
    background: var(--s2);
    border: 0;
    border-radius: var(--r-md);
    resize: vertical;
  }
  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--sp-3);
  }
  .files {
    display: flex;
    flex-wrap: wrap;
    gap: var(--sp-2);
  }
  .chip {
    height: var(--ctl-sm);
    padding: 0 var(--sp-2);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
</style>
