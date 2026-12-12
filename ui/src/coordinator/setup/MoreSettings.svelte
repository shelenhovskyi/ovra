<script lang="ts">
// The rows of the setup page's folded More that `team.set_more` keeps
// (docs/specs/coordinator-setup.md section 6); Tell me and Quiet hours sit
// in Working with you. Each row's chips say what they do in their
// tooltips; the folded row above names what differs.
import type { More, ProjectId, Template } from "../../lib/protocol";
import Chips from "./Chips.svelte";
import { AFTER_KEEP, atLimit, CHECK_IN, DEFAULT_LANDS, LANDS, LEAVE, MERGE, REPLIES, switchesTo } from "./words";

const {
  project,
  more,
  templates,
  onchange,
}: {
  project: ProjectId;
  more: More;
  templates: readonly Template[];
  onchange: (project: ProjectId, patch: Partial<More>) => void;
} = $props();

/** Pull request rows matter only where tasks may end as one. */
const lands = $derived(more.lands ?? DEFAULT_LANDS);

/** Only these can take over parts; a row with only "Wait" is not shown. */
const switches = $derived(switchesTo(templates));

/** The lines as the person typed them, one per line; empty lines are dropped. */
function lines(text: string): string[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l !== "");
}
</script>

<div class="xrow">
  <span class="text">Keep some of my plan</span>
  <Chips
    label="Keep some of my plan"
    testid="setup-leave"
    choices={LEAVE}
    value={more.leave_for_me ? (String(more.leave_for_me) as "10" | "20" | "30") : "off"}
    line={false}
    onpick={(p) => onchange(project, { leave_for_me: p === "off" ? undefined : Number(p) })}
  />
</div>

<div class="xrow">
  <span class="text">Ask about long tasks after</span>
  <Chips
    label="Ask about long tasks after"
    testid="setup-check-in"
    choices={CHECK_IN}
    value={more.check_in_after ? (String(more.check_in_after) as "1" | "2" | "4") : "off"}
    line={false}
    onpick={(h) => onchange(project, { check_in_after: h === "off" ? undefined : Number(h) })}
  />
</div>


<div class="xrow">
  <span class="text">Tasks end as</span>
  <Chips
    label="Tasks end as"
    testid="setup-lands"
    choices={LANDS}
    value={lands}
    line={false}
    onpick={(l) => onchange(project, { lands: l === DEFAULT_LANDS ? undefined : l })}
  />
</div>

<!-- After Keep is for tasks that keep; a pull request says where the work went (docs/specs/pr-first.md). -->
{#if lands === "keep"}
  <div class="xrow">
    <span class="text">After Keep</span>
    <Chips
      label="After Keep"
      testid="setup-after-keep"
      choices={AFTER_KEEP}
      value={more.after_keep ?? "nothing"}
      line={false}
      onpick={(a) => onchange(project, { after_keep: a === "nothing" ? undefined : a })}
    />
  </div>
{:else}
  <div class="xrow">
    <span class="text">Merges pull requests</span>
    <Chips
      label="Merges pull requests"
      testid="setup-merge"
      choices={MERGE}
      value={more.merge ?? "ask"}
      line={false}
      onpick={(m) => onchange(project, { merge: m })}
    />
  </div>

  <div class="xrow">
    <span class="text">Replies to comments</span>
    <Chips
      label="Replies to comments"
      testid="setup-replies"
      choices={REPLIES}
      value={more.replies ? "post" : "wait"}
      line={false}
      onpick={(r) => onchange(project, { replies: r === "post" ? true : undefined })}
    />
  </div>
{/if}

{#if switches.length > 0 || more.at_limit}
  <div class="xrow">
    <span class="text">When Claude hits its limit</span>
    <Chips
      label="When Claude hits its limit"
      testid="setup-at-limit"
      choices={atLimit(switches)}
      value={more.at_limit ?? "wait"}
      line={false}
      onpick={(t) => onchange(project, { at_limit: t === "wait" ? undefined : t })}
    />
  </div>
{/if}

<label class="done">
  <span class="text">Done means</span>
  <textarea
    rows="3"
    data-testid="setup-done-means"
    placeholder="One line each, such as: The tests pass"
    title="Every task's lead meets these lines before it asks for review, and the check before Keep reads the changes against them."
    value={(more.done_means ?? []).join("\n")}
    onchange={(e) => {
      const done = lines(e.currentTarget.value);
      onchange(project, { done_means: done.length > 0 ? done : undefined });
    }}
  ></textarea>
</label>

<style>
  .done {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
    padding-bottom: var(--sp-3);
  }
  /* A field as in the other panes: a grey box, no browser border. */
  .done textarea {
    padding: var(--sp-2) var(--sp-3);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
    resize: vertical;
  }
  @media (forced-colors: active) {
    .done textarea {
      border: 1px solid ButtonText;
    }
  }
</style>
