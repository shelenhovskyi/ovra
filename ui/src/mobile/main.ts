import { mount } from "svelte";
import "../shell/theme.css";
import "./mobile.css";
import { toggleSecrets } from "../kit/secrets";
import { startLook } from "../look/look.svelte";
import App from "./App.svelte";
import { browserStore } from "./identity";

const target = document.getElementById("app");
if (!target) throw new Error("#app element missing");

startLook();
// Keeps the app's files, so it opens and says so when the computer is off.
if ("serviceWorker" in navigator) void navigator.serviceWorker.register("/sw.js").catch(() => {});
// A press on a hidden key or access code shows it (kit/secrets.ts).
toggleSecrets(document);
mount(App, { target, props: { store: browserStore, origin: location.origin } });
