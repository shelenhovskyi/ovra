import { mount } from "svelte";
import "./shell/theme.css";
import { connect } from "./lib/transport";
import ListShell from "./shell/ListShell.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("#app element missing");

const transport = connect();
if (transport.remote) {
  // A remote machine's window has its own accent and title (ADR 0016).
  document.documentElement.dataset.remote = "";
  document.title = `Ovra on ${transport.remote.machine.name}`;
}
// The new window is the only one: a stored choice of the classic window or the
// board is ignored, as their palettes have no way back (both go next, X2).
mount(ListShell, { target, props: { transport } });
