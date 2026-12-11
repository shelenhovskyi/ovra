import { mount } from "svelte";
import "./shell/theme.css";
import { fetchGrammarsWith } from "./editor/grammar-fetch";
import { toggleSecrets } from "./kit/secrets";
import { connect } from "./lib/transport";
import { startLook } from "./look/look.svelte";
import ListShell from "./shell/ListShell.svelte";
import { fadeSchemeChanges } from "./shell/scheme-fade";
import { reportWindowErrors } from "./shell/window-errors";

const target = document.getElementById("app");
if (!target) throw new Error("#app element missing");

const transport = connect();
// Errors the page does not catch go into this run's crash report.
reportWindowErrors(transport);
fetchGrammarsWith(transport);
if (transport.remote) {
  // A remote machine's window has its own accent and title (ADR 0016).
  document.documentElement.dataset.remote = "";
  document.title = `Ovra on ${transport.remote.machine.name}`;
}
startLook();
// A press on a hidden key or access code shows it (kit/secrets.ts).
toggleSecrets(document);
fadeSchemeChanges();
mount(ListShell, { target, props: { transport } });
