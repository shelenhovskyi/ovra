<script lang="ts">
// "Needs you · N" in the top bar (docs/specs/redesign-board.md, N3): the one
// count, and the list of everything that waits. The list is built when it
// opens and kept as it was while it is open (`frozen`); closing it leaves
// the sheet behind as it was.
import { untrack } from "svelte";
import { riskMark } from "../access/levels";
import { agentSessions } from "../agents/sessions.svelte";
import { registerBoardCommand } from "../keys/board-commands";
import { announce } from "../kit/announce.svelte";
import Popover from "../kit/Popover.svelte";
import type { SessionId } from "../lib/protocol";
import { useOvra } from "../shell/context";
import { liveNeeds } from "./live.svelte";
import NeedsList from "./NeedsList.svelte";
import { frozen, type Need } from "./queue";
import { needsWalk, openNeed } from "./walk.svelte";

let { onclosed }: { /** After the list closed: the board tidies (ADR 0020). */ onclosed?: () => void } = $props();

const { transport, workspace } = useOvra();
const live = liveNeeds(transport);
const sessions = agentSessions(transport);

const count = $derived(live.list.length);
/** The list as it was when it opened; null while closed. */
let opened = $state<Need[] | null>(null);
let now = $state(Date.now());
const openTask = $derived(workspace.place.sheet?.kind === "task" ? workspace.place.sheet.session : null);

// Screen readers hear the count change, not only see it: once it rests for a
// second, so a start that brings several waits says one count, not a burst (A11Y-3).
const SETTLE_MS = 1000;
let heard = untrack(() => count);
$effect(() => {
  const now = count;
  if (now === heard) return;
  const wait = setTimeout(() => {
    heard = now;
    announce(now === 0 ? "Nothing needs you." : `Needs you: ${now}.`);
  }, SETTLE_MS);
  return () => clearTimeout(wait);
});

$effect(() => {
  if (!opened) return;
  now = Date.now();
  const tick = setInterval(() => (now = Date.now()), 30_000);
  return () => clearInterval(tick);
});

function toggle(): void {
  if (opened) close();
  else opened = [...live.list];
}

function close(): void {
  opened = null;
  onclosed?.();
}

function title(lead: SessionId): string {
  return sessions.byId.get(lead)?.title || "Task";
}

function mark(session: SessionId): string | null {
  const info = sessions.byId.get(session);
  return info ? riskMark(info) : null;
}

function open(need: Need): void {
  openNeed(workspace, need);
  close();
}

// Mod+J works wherever the board is: the top bar is always there.
const walk = needsWalk(transport);
$effect(() =>
  registerBoardCommand("needs.next", async () => {
    if (opened) close();
    if (!(await walk.go(workspace))) announce("Nothing else needs you.");
  }),
);
</script>

<div class="anchor">
  <button
    type="button"
    class="btn needs"
    class:waits={count > 0}
    data-testid="needs-button"
    aria-expanded={opened !== null}
    aria-haspopup="dialog"
    onclick={toggle}>Needs you · {count}</button
  >
  {#if opened}
    <div class="place">
      <Popover label="Needs you" onclose={close}>
        <div class="list" data-testid="needs-list">
          <NeedsList rows={frozen(opened, live.list)} {now} {title} {openTask} {mark} onopen={open} />
        </div>
      </Popover>
    </div>
  {/if}
</div>

<style>
  .anchor {
    position: relative;
    display: flex;
    min-width: 0;
  }
  .needs.waits {
    color: var(--waits);
  }
  .place {
    position: absolute;
    z-index: 10;
    top: calc(100% + var(--sp-1));
    left: 0;
    width: calc(var(--sp-12) * 9 + var(--sp-4));
    max-width: calc(100vw - 2 * var(--sp-4));
  }
  .list {
    max-height: 70vh;
    overflow: auto;
  }
</style>
