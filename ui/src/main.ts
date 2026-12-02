import { mount } from "svelte";
import "./shell/theme.css";
import { connect } from "./lib/transport";
import BoardShell from "./shell/BoardShell.svelte";
import ListShell from "./shell/ListShell.svelte";
import Shell from "./shell/Shell.svelte";
import { whichShell } from "./shell/which";

const target = document.getElementById("app");
if (!target) throw new Error("#app element missing");

const transport = connect();
if (transport.remote) {
  // A remote machine's window has its own accent and title (ADR 0016).
  document.documentElement.dataset.remote = "";
  document.title = `Ovra on ${transport.remote.machine.name}`;
}
// The new window grows beside the classic one behind a temporary switch (ADR 0020).
// All load at once, so the window's keys work as soon as the page has loaded.
const shells = { classic: Shell, new: ListShell, board: BoardShell };
mount(shells[whichShell()], { target, props: { transport } });
