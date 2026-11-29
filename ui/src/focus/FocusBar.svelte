<script lang="ts">
// The title bar in Tasks: the project and Tasks | Code, the way to files and
// code. Its empty space drags the window, like the IDE's.
import { listCommands } from "../keys/commands";
import { useOvra } from "../shell/context";
import ViewSwitch from "./ViewSwitch.svelte";

const { workspace } = useOvra();

function run(): void {
  void listCommands()
    .find((c) => c.id === "view.switch")
    ?.run();
}
</script>

<header class="bar" data-tauri-drag-region data-testid="focus-bar">
  <!-- Tasks is the whole page: the project is its top heading. -->
  <h1 class="project" data-tauri-drag-region>{workspace.project?.name ?? ""}</h1>
  <span class="spacer" data-tauri-drag-region></span>
  <ViewSwitch {run} />
</header>

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    box-sizing: border-box;
    height: 100%;
    padding: 0 12px;
    background: var(--s0);
    user-select: none;
  }
  /* The desktop app's overlay title bar: room for the traffic lights, as in TitleBar. */
  :global([data-chrome="overlay"]) .bar {
    padding-left: 88px;
  }
  .project {
    margin: 0;
    font: inherit;
    color: var(--text-2);
  }
  .spacer {
    flex: 1;
  }
</style>
