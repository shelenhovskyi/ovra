<script lang="ts">
// The rows of the setup page's More settings that `team.set_more` keeps
// (docs/specs/coordinator-setup.md section 6). Each row's chips say what
// they do in their tooltips; the folded row above names what differs.
import type { More, ProjectId, Template } from "../../lib/protocol";
import Chips from "./Chips.svelte";
import { AFTER_KEEP, atLimit, CHECK_IN, LEAVE, OWN_MODEL, QUIET, REPORTS, switchesTo } from "./words";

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

/** Only these can take over parts; a row with only "Wait" is not shown. */
const switches = $derived(switchesTo(templates));

/**
 * `patch` with the person's time zone, which the daily report and quiet
 * hours read; dropped once neither is on.
 */
function zoned(patch: Partial<More>): Partial<More> {
  const next = { ...more, ...patch };
  const needs = next.reports === "daily" || next.quiet !== undefined;
  return { ...patch, time_zone: needs ? Intl.DateTimeFormat().resolvedOptions().timeZone : undefined };
}

/** The other end of quiet hours, kept when one time changes; an empty field leaves them. */
function setQuiet(end: "from" | "to", time: string): void {
  if (!more.quiet || time === "") return;
  onchange(project, zoned({ quiet: { ...more.quiet, [end]: time } }));
}

/** The lines as the person typed them, one per line; empty lines are dropped. */
function lines(text: string): string[] {
  return text
    .split("\n")
    .map((l) => l.trim())
    .filter((l) => l !== "");
}
</script>

<div class="mrow">
  <span class="name">Leave for me</span>
  <Chips
    label="Leave for me"
    testid="setup-leave"
    choices={LEAVE}
    value={more.leave_for_me ? (String(more.leave_for_me) as "10" | "20" | "30") : "off"}
    line={false}
    onpick={(p) => onchange(project, { leave_for_me: p === "off" ? undefined : Number(p) })}
  />
</div>

<div class="mrow">
  <span class="name">Check in after</span>
  <Chips
    label="Check in after"
    testid="setup-check-in"
    choices={CHECK_IN}
    value={more.check_in_after ? (String(more.check_in_after) as "1" | "2" | "4") : "off"}
    line={false}
    onpick={(h) => onchange(project, { check_in_after: h === "off" ? undefined : Number(h) })}
  />
</div>

<div class="mrow">
  <span class="name">After Keep</span>
  <Chips
    label="After Keep"
    testid="setup-after-keep"
    choices={AFTER_KEEP}
    value={more.after_keep ?? "nothing"}
    line={false}
    onpick={(a) => onchange(project, { after_keep: a === "nothing" ? undefined : a })}
  />
</div>

{#if switches.length > 0 || more.at_limit}
  <div class="mrow">
    <span class="name">When Claude hits its limit</span>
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

<div class="mrow">
  <span class="name">Reports</span>
  <Chips
    label="Reports"
    testid="setup-reports"
    choices={REPORTS}
    value={more.reports ?? "ends"}
    line={false}
    onpick={(r) => onchange(project, zoned({ reports: r === "ends" ? undefined : r }))}
  />
</div>

<div class="mrow">
  <span class="name">Quiet hours</span>
  <span class="quiet">
    {#if more.quiet}
      <input
        type="time"
        aria-label="Quiet from"
        data-testid="setup-quiet-from"
        value={more.quiet.from}
        onchange={(e) => setQuiet("from", e.currentTarget.value)}
      />–<input
        type="time"
        aria-label="Quiet until"
        data-testid="setup-quiet-to"
        value={more.quiet.to}
        onchange={(e) => setQuiet("to", e.currentTarget.value)}
      />
    {/if}
    <Chips
      label="Quiet hours"
      testid="setup-quiet"
      choices={QUIET}
      value={more.quiet ? "on" : "off"}
      line={false}
      onpick={(q) =>
        onchange(project, zoned({ quiet: q === "on" ? { from: "22:00", to: "08:00" } : undefined }))}
    />
  </span>
</div>

<label class="done">
  <span class="name">Done means</span>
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

<div class="mrow">
  <span class="name">Its own model</span>
  <Chips
    label="Its own model"
    testid="setup-own-model"
    choices={OWN_MODEL}
    value={more.model === "opus" ? "opus" : "sonnet"}
    line={false}
    onpick={(m) => onchange(project, { model: m === "opus" ? "opus" : undefined })}
  />
</div>

<style>
  .done {
    display: flex;
    flex-direction: column;
    gap: var(--sp-1);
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
  .quiet {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  .quiet input {
    padding: var(--sp-1) var(--sp-2);
    color: var(--text);
    background: var(--s3);
    border: 0;
    border-radius: var(--r-control);
  }
  .mrow {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    gap: var(--sp-1) var(--sp-4);
  }
</style>
