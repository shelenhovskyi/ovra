import { mount } from "svelte";
import "../shell/theme.css";
import { startLook } from "../look/look.svelte";
import { appBridge } from "./bridge";
import Panel from "./Panel.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("#app element missing");
startLook();
mount(Panel, { target, props: { bridge: appBridge() } });
