<script lang="ts">
// The four places of the phone app, at the bottom where a thumb reaches.
// Needs you carries the same count as the computer.

import Icon from "../shell/Icon.svelte";
import type { IconName } from "../shell/icons";
import { href, type Tab } from "./route";

let { current, waiting }: { current: Tab; waiting: number } = $props();

const TABS: { tab: Tab; label: string; icon: IconName }[] = [
  { tab: "home", label: "Needs you", icon: "bell" },
  { tab: "tasks", label: "Tasks", icon: "checked" },
  { tab: "coordinator", label: "Coordinator", icon: "agent" },
  { tab: "computer", label: "Computer", icon: "monitor" },
];
</script>

<nav class="tabs" aria-label="Places">
  {#each TABS as { tab, label, icon } (tab)}
    <a href={href({ screen: tab })} aria-current={current === tab ? "page" : undefined}>
      <span class="glyph">
        <Icon name={icon} />
        {#if tab === "home" && waiting > 0}<span class="badge" aria-hidden="true">{waiting}</span>{/if}
      </span>
      <span>{label}</span>
      {#if tab === "home" && waiting > 0}<span class="sr">, {waiting} waiting</span>{/if}
    </a>
  {/each}
</nav>

<style>
  .tabs {
    flex: none;
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    background: var(--s0);
    border-top: 1px solid var(--separator);
    padding-bottom: env(safe-area-inset-bottom);
  }
  a {
    display: grid;
    justify-items: center;
    align-content: center;
    gap: 2px;
    min-height: 3.25rem;
    padding: var(--sp-1) 0;
    color: var(--text-2);
    font: 500 0.6875rem / 0.875rem var(--font);
    text-decoration: none;
  }
  a[aria-current="page"] {
    color: var(--accent);
  }
  .glyph {
    position: relative;
    display: grid;
  }
  .glyph :global(.icon) {
    width: 1.5rem;
    height: 1.5rem;
  }
  .badge {
    position: absolute;
    top: -4px;
    left: calc(100% - 6px);
    min-width: 1.125rem;
    height: 1.125rem;
    padding: 0 var(--sp-1);
    border-radius: 999px;
    background: var(--waits-fill);
    /* The desk's colour: dark on the dark theme's light amber, light on the light theme's deep one. */
    color: var(--s0);
    font: 700 0.6875rem / 1.125rem var(--font);
    text-align: center;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
