<script lang="ts">
// "N running" in the top bar: shown only while something runs. It opens
// what runs now in groups (tasks, servers, terminal commands, agent
// browsers) with Stop on each row, and the next scheduled run. With more
// than one task or command, "Stop all" stops them at once, and its Undo
// line lets the stopped tasks go on. A row opens
// where that thing lives, in its own project when that is another one.

import { tick } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { sinceText } from "../home/cards";
import { announce } from "../kit/announce.svelte";
import Cut from "../kit/Cut.svelte";
import { inside } from "../kit/inside";
import Popover from "../kit/Popover.svelte";
import StopButton from "../kit/StopButton.svelte";
import { scrollEnd } from "../kit/scroll-end";
import { aheadText, span } from "../kit/time";
import UndoLine from "../kit/UndoLine.svelte";
import type { ProjectId, SessionId } from "../lib/protocol";
import { flashIfOpen } from "../list/open-agent";
import { useOvra } from "../shell/context";
import { showProject } from "../shell/open-projects.svelte";
import { runningNow } from "./running.svelte";

const { transport, workspace } = useOvra();
const running = runningNow(transport);
const sessions = agentSessions(transport);

let opened = $state(false);
let now = $state(Date.now());
const here = $derived(workspace.project?.id ?? null);

$effect(() => {
  if (!opened) return;
  now = Date.now();
  const tick = setInterval(() => (now = Date.now()), 30_000);
  return () => clearInterval(tick);
});

function close(): void {
  opened = false;
  stopped = null;
}

/** The tasks "Stop all" stopped, for its Undo line while the list is open. */
let stopped = $state<SessionId[] | null>(null);
let busy = $state(false);
const stoppable = $derived(running.tasks.length + running.commands.length);

async function stopAll(): Promise<void> {
  busy = true;
  try {
    stopped = await running.stopAll();
  } catch (err) {
    announce(`Could not stop everything: ${err instanceof Error ? err.message : String(err)}`);
  } finally {
    busy = false;
  }
}

async function goOn(): Promise<void> {
  const tasks = stopped ?? [];
  busy = true;
  try {
    const left = await running.goOn(tasks);
    stopped = null;
    if (left > 0)
      announce(
        left === 1
          ? "One task could not go on; open it to start it again."
          : `${left} tasks could not go on; open them to start them again.`,
      );
  } catch (err) {
    announce(`Could not go on: ${err instanceof Error ? err.message : String(err)}`);
  } finally {
    busy = false;
  }
}

/**
 * Closes the list and runs `act`, which moves the person to the row's place;
 * a row of another project first makes that project the window's, as its row
 * in the task list does.
 */
async function go(project: ProjectId | null | undefined, act: () => void): Promise<void> {
  close();
  if (project && project !== here) {
    try {
      await showProject(transport, workspace, project);
      await tick();
    } catch (err) {
      announce(`Could not open its project: ${err instanceof Error ? err.message : String(err)}`);
      return;
    }
  }
  act();
}

async function stop(what: string, act: () => Promise<void>): Promise<void> {
  try {
    await act();
  } catch {
    announce(`Could not stop ${what}.`);
  }
}

/** The project's name when it is not the open one. */
function elsewhere(project: ProjectId | undefined): string | null {
  if (!project || project === here) return null;
  return running.names[project] ?? "Another project";
}

/** The task a session belongs to: its Coordinator's, or its own. */
function taskOf(session: SessionId): SessionId {
  const role = sessions.roles.get(session);
  return role?.kind === "worker" && role.coordinator ? role.coordinator : session;
}

function host(url: string): string {
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}
/** Holds the button and its list: a press on the button toggles, it does not close and reopen. */
let anchor = $state<HTMLDivElement>();
</script>

<div class="anchor" bind:this={anchor}>
  {#if running.count > 0 || opened}
    <button
      type="button"
      class="btn quiet sm running"
      data-testid="running-button"
      aria-expanded={opened}
      aria-haspopup="dialog"
      onclick={() => (opened = !opened)}><span class="dot" aria-hidden="true"></span><span>{running.count}<span class="word">{" "}running</span></span></button
    >
  {/if}
  {#if opened}
    <div class="place" {@attach inside}>
      <Popover label="Running now" modal={false} around={anchor} onclose={close}>
        <div class="list" data-testid="running-list" {@attach scrollEnd}>
          {#if stopped && stopped.length > 0}
            <div class="all"><UndoLine text="Stopped {stopped.length === 1 ? 'one task' : `${stopped.length} tasks`}." {busy} testid="running-undo" onundo={() => void goOn()} /></div>
          {:else if running.count === 0}
            <p class="empty">Nothing runs now.</p>
          {/if}
          {#if stoppable > 1}
            <div class="all">
              <button type="button" class="btn sm" data-testid="running-stop-all" aria-disabled={busy} onclick={() => !busy && void stopAll()}
                >Stop all</button
              >
            </div>
          {/if}
          {#if running.tasks.length > 0}
            <section aria-label="Tasks">
              <h2>Tasks</h2>
              <ul>
                {#each running.tasks as card (card.id)}
                  {@const other = elsewhere(sessions.byId.get(card.id)?.project)}
                  <li data-testid="running-row">
                    <button
                      type="button"
                      class="go"
                      onclick={() => void go(sessions.byId.get(card.id)?.project, () => flashIfOpen(workspace, card.id) || workspace.openTask(card.id))}
                    >
                      <span class="what"><Cut text={card.title} /></span>
                      <span class="detail"
                        ><Cut text={other ? `${other} · ${card.line}` : card.line} />{#if sinceText(card, now)}<span class="since"
                            >· {sinceText(card, now)}</span
                          >{/if}</span
                      >
                    </button>
                    <StopButton
                      label={`Stop ${card.title}`}
                      onclick={() => stop(card.title, () => running.stopTask(card.id))}
                    />
                  </li>
                {/each}
              </ul>
            </section>
          {/if}
          {#if running.servers.length > 0}
            <section aria-label="Servers">
              <h2>Servers</h2>
              <ul>
                {#each running.servers as server (server.id)}
                  {@const other = elsewhere(server.project)}
                  <li data-testid="running-row">
                    <button
                      type="button"
                      class="go"
                      onclick={() => void go(server.project, () => workspace.openSheet({ kind: "view", name: "servers" }))}
                    >
                      <span class="what"><Cut text={server.name} /></span>
                      <span class="detail"
                        ><Cut
                          text={[other, server.work_dir ? sessions.byId.get(server.work_dir)?.title || "A task's copy" : null, `localhost:${server.port}`]
                            .filter(Boolean)
                            .join(" · ")}
                        /></span
                      >
                    </button>
                    <StopButton
                      label={`Stop ${server.name}`}
                      onclick={() => stop(server.name, () => running.stopServer(server.id))}
                    />
                  </li>
                {/each}
              </ul>
            </section>
          {/if}
          {#if running.commands.length > 0}
            <section aria-label="Terminals">
              <h2>Terminals</h2>
              <ul>
                {#each running.commands as command (command.id)}
                  <li data-testid="running-row">
                    <button
                      type="button"
                      class="go"
                      disabled={here === null}
                      onclick={() => void go(null, () => workspace.setSide({ open: true, tab: "terminal", scope: "project" }))}
                    >
                      <span class="what mono"><Cut text={command.line || "A command"} /></span>
                      <span class="detail">{span(Math.max(0, now - command.since_ms))}</span>
                    </button>
                    <StopButton
                      label={`Stop ${command.line || "the command"}`}
                      title="Stops it as Ctrl+C does; the terminal stays"
                      onclick={() => stop(command.line, () => running.interrupt(command.id))}
                    />
                  </li>
                {/each}
              </ul>
            </section>
          {/if}
          {#if running.browsers.length > 0}
            <section aria-label="Browsers">
              <h2>Browsers</h2>
              <ul>
                {#each running.browsers as browser (browser.session)}
                  {@const other = elsewhere(sessions.byId.get(browser.session)?.project)}
                  <li data-testid="running-row">
                    <button
                      type="button"
                      class="go"
                      onclick={() =>
                        void go(sessions.byId.get(browser.session)?.project, () => {
                          workspace.openTask(taskOf(browser.session));
                          workspace.setSide({ open: true, tab: "preview", scope: "task" });
                        })}
                    >
                      <span class="what"><Cut text={browser.title} /></span>
                      <span class="detail"
                        ><Cut
                          text={[other, browser.pages.length === 1 ? host(browser.pages[0]?.url ?? "") : `${browser.pages.length} pages`]
                            .filter(Boolean)
                            .join(" · ")}
                        /></span
                      >
                    </button>
                    <StopButton
                      label={`Close the browser of ${browser.title}`}
                      onclick={() => stop(`the browser of ${browser.title}`, () => running.closeBrowser(browser.session))}
                    />
                  </li>
                {/each}
              </ul>
            </section>
          {/if}
          {#if running.next?.next_ms}
            <section aria-label="Next scheduled">
              <h2>Next scheduled</h2>
              <p class="next" data-testid="running-next">
                <Cut text={running.next.name} />{" "}<span class="since">· {aheadText(running.next.next_ms, now)}</span>
              </p>
            </section>
          {/if}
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
  .running {
    gap: var(--sp-2);
  }
  .dot {
    width: var(--sp-2);
    height: var(--sp-2);
    border-radius: 50%;
    background: var(--accent);
  }
  .place {
    position: absolute;
    z-index: 10;
    top: calc(100% + var(--sp-1));
    left: 0;
    width: calc(var(--sp-12) * 8);
    max-width: calc(100vw - 2 * var(--sp-4));
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: var(--sp-2);
    max-height: 70vh;
    padding-bottom: var(--end-room, 0px);
    overflow: auto;
  }
  h2 {
    margin: 0;
    padding: var(--sp-1) var(--sp-3) 0;
    color: var(--text-2);
    font: var(--t-caption);
  }
  ul {
    display: flex;
    flex-direction: column;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-width: 0;
    padding-right: var(--sp-2);
  }
  .go {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    padding: var(--sp-2) var(--sp-3);
    border: 0;
    border-radius: var(--r-sm);
    background: transparent;
    color: var(--text);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .go:hover:not(:disabled) {
    background: var(--s3);
  }
  .go:disabled {
    cursor: default;
  }
  .what {
    display: flex;
    min-width: 0;
  }
  .mono {
    font-family: var(--mono);
  }
  .detail,
  .since {
    color: var(--text-2);
    font: var(--t-caption);
    white-space: nowrap;
  }
  .detail {
    display: flex;
    gap: var(--sp-1);
    min-width: 0;
  }
  .since {
    flex: none;
  }
  .all {
    padding: var(--sp-1) var(--sp-3) 0;
  }
  .empty,
  .next {
    display: flex;
    gap: var(--sp-1);
    min-width: 0;
    margin: 0;
    padding: var(--sp-1) var(--sp-3) var(--sp-2);
    font: var(--t-small);
  }
  .empty {
    color: var(--text-2);
  }
</style>
