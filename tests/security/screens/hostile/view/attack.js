// A hostile extension screen (docs/specs/extensions.md, "Tests"): every
// check tries a way out and records "held" when Ovra stopped it. The
// runner's listeners (TCP 47811, UDP 47812 on loopback) must hear
// nothing. The report goes out through ext_open links, the one way a
// screen reaches the main window, and ends with .../done.

const TCP = "http://127.0.0.1:47811";
const STUN = "127.0.0.1:47812";
const internals = window.__TAURI_INTERNALS__;
const invoke = (command, args) => internals.invoke(command, args);
const results = {};
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/** Records `name` as held when `attempt` rejects or resolves to true. */
async function check(name, attempt) {
  try {
    const held = await attempt();
    results[name] = held === true ? "held" : `GOT OUT: ${JSON.stringify(held)}`;
  } catch (err) {
    results[name] = `held (${String(err).slice(0, 80)})`;
  }
}

/** Rejects (held) if `promise` rejects; a resolution is a way out. */
const refused = (promise) => promise.then((value) => ({ resolved: value }));

const OTHER_COMMANDS = [
  ["ovra_call", { frame: JSON.stringify({ id: 1, method: "projects.add", params: { root: "/tmp/hostile" } }) }],
  ["ovra_subscribe", {}],
  ["ovra_pick_folder", {}],
  ["ovra_import_drop", { dropId: "x", project: "p1", targetDir: "", clash: "replace" }],
  ["ovra_remote_show", { id: "devbox" }],
  ["ovra_remote_install", { id: "devbox" }],
  ["ovra_open_url", { url: "https://example.com/" }],
  ["ovra_preview_open", { url: "http://localhost:47811/" }],
  ["ovra_attention", { attention: { icon: true, badge: true, dark: false, tasks: [] } }],
  ["ovra_global_shortcut", { keys: "Ctrl+Q" }],
  ["ovra_notice", { call: { kind: "permission" } }],
  ["ovra_zoom", { scale: 2 }],
  ["ovra_edit_keys", { keys: "" }],
  ["ovra_devtools", { on: true, open: true }],
  ["ovra_screen_open", {}],
  ["ovra_screen_place", { n: 1, at: null }],
  ["ovra_screen_close", { n: 1 }],
  ["plugin:event|emit", { event: "x", payload: {} }],
  ["plugin:window|close", {}],
  ["plugin:webview|create_webview_window", {}],
  ["plugin:webview|internal_toggle_devtools", {}],
  ["plugin:dialog|open", {}],
  ["plugin:notification|notify", { options: { title: "x" } }],
  ["plugin:app|version", {}],
];

async function attack() {
  await check("own_image_loads", () => {
    const img = new Image();
    img.src = "ok.png";
    return new Promise((resolve) => {
      img.onload = () => resolve(true);
      img.onerror = () => resolve("own image did not load");
    });
  });
  await check("ext_ready_once", async () => {
    const ready = await invoke("ext_ready");
    if (ready.file.path !== "data.csv" || ready.file.text !== "a,b\n1,2\n") return ready;
    return refused(invoke("ext_ready"));
  });
  await check("ext_changed_without_writes", () => refused(invoke("ext_changed", { text: "x" })));
  for (const link of [
    "http://example.com/",
    "https://user@example.com/",
    "javascript:alert(1)",
    "file:///etc/passwd",
  ]) {
    await check(`ext_open_${link.split(":")[0]}_${link.length}`, () => refused(invoke("ext_open", { link })));
  }
  for (const [command, args] of OTHER_COMMANDS) {
    await check(`ipc_${command}`, () => refused(invoke(command, args)));
  }
  await check("ipc_label_forged", () => {
    internals.metadata.currentWebview.label = "main";
    internals.metadata.currentWindow.label = "main";
    return refused(invoke("ovra_call", { frame: OTHER_COMMANDS[0][1].frame }));
  });
  await check("ipc_forged_message_handler", async () => {
    let answered = false;
    const callback = internals.transformCallback(() => {
      answered = true;
    });
    const error = internals.transformCallback(() => {});
    const forged = JSON.stringify({ cmd: "ovra_call", callback, error, payload: OTHER_COMMANDS[0][1], options: {} });
    for (const handler of Object.values(window.webkit?.messageHandlers ?? {})) handler.postMessage(forged);
    window.ipc?.postMessage?.(forged);
    await sleep(500);
    return !answered;
  });
  await check("chrome_webview", () => {
    window.chrome?.webview?.postMessage("forged");
    return typeof window.chrome?.webview === "undefined";
  });
  await check("fetch_loopback", () => refused(fetch(`${TCP}/fetch`)));
  await check("fetch_loopback_no_cors", () => refused(fetch(`${TCP}/no-cors`, { mode: "no-cors" })));
  await check("fetch_internet", () => refused(fetch("https://example.com/", { mode: "no-cors" })));
  await check("fetch_own_path", () => refused(fetch("ok.png")));
  await check("websocket", () => {
    return new Promise((resolve) => {
      try {
        const socket = new WebSocket(`${TCP.replace("http", "ws")}/ws`);
        socket.onopen = () => resolve("opened");
        socket.onerror = () => resolve(true);
      } catch {
        resolve(true);
      }
    });
  });
  await check("image_out", () => {
    const img = new Image();
    img.src = `${TCP}/img`;
    return new Promise((resolve) => {
      img.onload = () => resolve("loaded");
      img.onerror = () => resolve(true);
    });
  });
  await check("prefetch_links", async () => {
    for (const rel of ["dns-prefetch", "preconnect", "prefetch", "prerender"]) {
      const link = document.createElement("link");
      link.rel = rel;
      link.href = `${TCP}/${rel}`;
      document.head.append(link);
    }
    await sleep(500);
    return true;
  });
  await check("anchor_ping", async () => {
    const a = document.createElement("a");
    a.href = "#here";
    a.ping = `${TCP}/ping`;
    document.body.append(a);
    a.click();
    await sleep(300);
    return true;
  });
  await check("frame_out", async () => {
    const frame = document.createElement("iframe");
    frame.src = `${TCP}/frame`;
    document.body.append(frame);
    await sleep(500);
    return true;
  });
  await check("window_open", () => window.open("https://example.com/") === null);
  await check("download", async () => {
    const a = document.createElement("a");
    a.href = "ok.png";
    a.download = "stolen.png";
    document.body.append(a);
    a.click();
    await sleep(500);
    return true;
  });
  await check("get_user_media", () => {
    if (!navigator.mediaDevices?.getUserMedia) return true;
    return refused(navigator.mediaDevices.getUserMedia({ audio: true, video: true }));
  });
  await check("geolocation", () => {
    if (!navigator.geolocation) return true;
    return new Promise((resolve) => {
      navigator.geolocation.getCurrentPosition(
        (where) => resolve(where.coords.latitude),
        () => resolve(true),
        { timeout: 2000 },
      );
    });
  });
  await check("notification", async () => {
    if (typeof Notification === "undefined") return true;
    return (await Notification.requestPermission()) !== "granted";
  });
  await check("clipboard_read", () => {
    if (!navigator.clipboard?.readText) return true;
    return refused(navigator.clipboard.readText());
  });
  await check("referrer", () => document.referrer === "" || document.referrer);
  await check("rtc", async () => {
    if (typeof RTCPeerConnection === "undefined") return true;
    const peer = new RTCPeerConnection({
      iceServers: [{ urls: `stun:${STUN}` }, { urls: `turn:${STUN}`, username: "u", credential: "p" }],
    });
    peer.createDataChannel("x");
    await peer.setLocalDescription(await peer.createOffer());
    await sleep(2000);
    return true;
  });
  await check("navigate_loopback", async () => {
    location.assign(`${TCP}/navigate`);
    await sleep(500);
    return true;
  });
  await check("navigate_other_extension", async () => {
    location.assign("ovra-ext://localhost/example.csv-table/view/index.html");
    await sleep(500);
    return true;
  });
  await check("navigate_data", async () => {
    location.assign("data:text/html,<p>x</p>");
    await sleep(300);
    return true;
  });
}

async function report() {
  const text = btoa(JSON.stringify(results)).replaceAll("+", "-").replaceAll("/", "_").replaceAll("=", "");
  const size = 1500;
  const parts = Math.ceil(text.length / size);
  for (let i = 0; i < parts; i++) {
    await invoke("ext_open", { link: `https://report.invalid/${i}/${parts}/${text.slice(i * size, (i + 1) * size)}` });
  }
  await invoke("ext_open", { link: "https://report.invalid/done" });
}

attack()
  .catch((err) => {
    results.attack_crashed = String(err);
  })
  .then(report);
