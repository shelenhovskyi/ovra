# Extension screens: engine spike (E3a), Linux

Spike for `docs/specs/extensions.md`, "Level 4: screens for a file type",
step E3a, 2026-12-05. The spike code was a throwaway Tauri app outside the
repository; the snippets below are the parts that matter. Linux
(WebKitGTK) only; macOS and Windows are a checklist at the end.

## Setup

- Ubuntu 24.04 container, Xvfb (`xvfb-run`), no GPU (software rendering).
- `libwebkit2gtk-4.1-0` 2.52.6-0ubuntu0.24.04.2 (user agent
  `AppleWebKit/605.1.15 ... Version/60.5`).
- `tauri` 2.12.7 with feature `unstable`, `tauri-runtime-wry` 2.12.5,
  `wry` 0.57.3, `webkit2gtk` (crate) 2.0.2 with `v2_40`, `gtk` 0.18.2: the
  versions in Ovra's `Cargo.lock`.
- Main window from `tauri.conf.json` (label `main`, so a `WebviewWindow`,
  as in Ovra), page at `tauri://localhost`. Capabilities:
  `main.json` `"webviews": ["main"]` with `main_cmd` and `report`;
  `ext.json` `"webviews": ["ext-screen-*"]` with `ext_ready` and `report`.
- Child added from Rust with `main.window().add_child(...)`, label
  `ext-screen-1`, page from the custom protocol `ovra-ext://localhost/csv/`.
- A local "outside" HTTP server on `127.0.0.1:8099` that prints every
  request, and in one run a logging proxy on `127.0.0.1:8098` that answers
  403 to everything. Pages reported through `invoke('report')`, printed by
  the command with the caller's label.

The child webview was built like this:

```rust
WebviewBuilder::new(label, WebviewUrl::CustomProtocol(url))
    .incognito(true)
    .data_directory(unique_dir_per_screen) // see a.4: required
    .proxy_url(Url::parse("http://127.0.0.1:1")?)
    .disable_drag_drop_handler()
    .on_navigation(|url| url.scheme() == "ovra-ext"
        && url.host_str() == Some("localhost")
        && url.path().starts_with("/csv/"))
    .on_new_window(|_, _| NewWindowResponse::Deny)
    .on_download(|_, _| false)
```

and then, before it navigated to the test page, through `with_webview`:

```rust
let s = WebViewExt::settings(&pw.inner()).unwrap();
s.set_enable_webrtc(false);
s.set_enable_media_stream(false);
assert!(!s.enables_webrtc());
pw.inner().connect_permission_request(|_, req| { req.deny(); true });
```

## Answers

| #   | Question                                                                   | Answer on Linux                                                                                       |
| --- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| a   | Child webview with its own label; place, resize, close                     | Yes for label, ACL and close; **no for place and resize through Tauri** (GtkOverlay workaround works) |
| a   | `"webviews": ["ext-screen-*"]` grants only the child; main's refused to it | Yes, both ways                                                                                        |
| b   | Own ephemeral data store, separate web process                             | Yes (with a unique `data_directory` per screen, a.4)                                                  |
| c   | WebRTC off, set and read back                                              | Yes (setting readable); RTCPeerConnection undefined                                                   |
| c   | Refusing proxy on the ephemeral context; fetch/img out fails without CSP   | Yes by behaviour; **cannot be read back** through the API                                             |
| d   | Protocol handler sees the label; sets CSP and headers                      | Yes                                                                                                   |
| d   | Tauri IPC works under `connect-src 'none'`                                 | Yes, through the `postMessage` fallback                                                               |
| e   | Navigation, download, new window, permission requests refused              | Yes (details below)                                                                                   |

### a. Multi-webview

1. `Window::add_child` on the main `WebviewWindow` works: the child has
   label `ext-screen-1`, `child.window().label() == "main"`, and
   `window.webviews()` lists `["main", "ext-screen-1"]`.
2. **Placement does not work through Tauri on Linux.** `tauri-runtime-wry`
   builds every child with `build_gtk(window.default_vbox())`, and wry's
   `add_to_container` packs a webview into a `GtkBox` with `pack_start`;
   bounds are applied only to a `GtkFixed` parent or an X11 child. The
   child asked for (20, 120, 500x400) and, after `set_position(50, 200)`
   and `set_size(300x200)`, both webviews still reported
   `pos (0, 0) size 900x350`: the window's 700 px split in two, stacked.
3. Workaround that worked: in `main.with_webview`, take the main
   `WebKitWebView` widget and the child's widget out of the `GtkBox`, put
   them in a `GtkOverlay` (main as its child, the screen as an overlay with
   `halign/valign Start`, margins for x/y, `set_size_request` for w/h) and
   pack the overlay back. The screenshot showed the main page full size
   and the screen drawn at the requested place on top. This needs the
   `gtk` crate in `app/` (MIT, already in the lockfile through Tauri) and
   Ovra keeps the geometry itself: Tauri's `position()`/`size()` are wrong
   afterwards (child reported 900x500). Alternatives: wait for Tauri to
   use `GtkFixed` for children on Linux, or build the window with a
   `GtkFixed` ourselves.
4. **An incognito child needs its own `data_directory` key.** On Linux
   `tauri-runtime-wry` keeps one `WebContext` per `data_directory` and
   registers custom protocols (`tauri`, `ipc`, `ovra-ext`) only the first
   time a key is used. wry, for `incognito(true)`, ignores that context and
   creates a fresh `WebContext::new_ephemeral()`, registering on it only the
   protocols Tauri passed. A child without a `data_directory` shares the
   main webview's key (`None`), gets no protocols, and loads nothing: the
   handler was never called and no `invoke` arrived (`ext-screen-2` in the
   runs). With a unique `data_directory` per screen everything worked.
   Side effect: Tauri also creates the unused persistent context for that
   key, and WebKit writes `hsts-storage.sqlite`, `WebKitCache/`,
   `mediakeys/` and `storage/salt` there (no page data). The spec's
   `<data>/webview/ext-screens/`, emptied at start, fits: one subfolder
   per screen, removed when it closes.
5. `child.close()` removes it from `window.webviews()` and its
   `WebKitWebProcess` exits. One extra `WebKitNetworkProcess` stayed until
   the app quit; whether one stays per opened screen is not checked.

### a. Capabilities by webview

From the child (`ext-screen-1`):

```
ext_ready = {"label":"ext-screen-1","window":"main"}
main_cmd  = ERR main_cmd not allowed on window "main", webview "ext-screen-1", URL: local
            allowed on: [webviews: "main", URL: local]
plugin:event|emit, plugin:window|close, plugin:webview|set_webview_position,
plugin:app|version = ERR ... not allowed
```

From the main webview: `ext_ready = ERR ext_ready not allowed on window
"main", webview "main"`. Pages from a custom protocol the app registered
count as `URL: local` (`Webview::is_local_url`), so no `remote` section is
needed in `ext-screen.json`. The child gets the full
`__TAURI_INTERNALS__`; `__TAURI_INVOKE_KEY__` is not a global, but the key
travels in every message the page can intercept, so treat it as known to
the screen (the spec already does not rely on it).

`tauri::WebviewWindow` as a command argument resolves for a child of a
webview window too (its `label()` is the webview's), but `tauri::Webview`
is the type that says what is checked; Ovra's commands take it since
`fix(app): scope capabilities by webview label`.

### b. Data store and process

```
CONTEXT [main]         ctx=0x...bbd0 ephemeral=false
CONTEXT [ext-screen-1] ctx=0x...c5f0 same_as_main=false ephemeral=true base_data_dir=None
```

- `localStorage.getItem('secret')` (set by main) is `null` in the screen;
  `document.cookie` is empty.
- Processes (`ps`): before the child one `WebKitNetworkProcess` and one
  `WebKitWebProcess`; after `add_child` two of each. The screen has its
  own web process and its own network process.
- Nothing beyond `incognito(true)` (plus the data-directory key of a.4) is
  needed; no `with_webview` context swap.

### c. WebRTC and network

- `enable-webrtc` was already `false` by default in this build, before the
  spike set it; `RTCPeerConnection` is `undefined` in the screen and in
  Ovra's own page. `enable-media-stream` defaulted to `true`; set to
  `false`, `navigator.mediaDevices` is gone. Other distributions build
  WebKitGTK with WebRTC, so set both and assert the read-back, as the spec
  says. Set them in `with_webview` before the first real navigation (the
  child was created on an empty page of its own path, then navigated).
- Proxy: `WebviewBuilder::proxy_url` sets `NetworkProxyMode::Custom` on the
  data manager of the context the webview really uses (the ephemeral one).
  A page served **without** CSP:

  | Request from the no-CSP page                       | No proxy (control)    | Proxy 127.0.0.1:8098 (logs, 403)                 | Proxy 127.0.0.1:1 (refused) |
  | -------------------------------------------------- | --------------------- | ------------------------------------------------ | --------------------------- |
  | `fetch('http://127.0.0.1:8099/...')`               | 200, server saw it    | failed; proxy saw `GET http://127.0.0.1:8099/..` | failed                      |
  | `fetch('http://10.255.255.1:8099/')`               | failed (no such host) | failed; proxy saw it                             | failed                      |
  | `fetch('https://example.com/', {mode: 'no-cors'})` | opaque (reached)      | **opaque**; proxy saw `CONNECT example.com:443`  | failed                      |
  | `<img src=http://127.0.0.1:8099/..>`               | server saw it         | error; proxy saw it                              | error                       |
  | `new WebSocket('ws://127.0.0.1:8099')`             | server saw it         | error; proxy saw it                              | error                       |

  Loopback is proxied too (empty ignore list). A proxy that answers (even
  403) makes a `no-cors` fetch resolve as opaque, which says nothing but
  "answered"; a proxy that refuses the connection fails every request.
  Use `127.0.0.1:1`: a port below 1024 that no unprivileged program can
  listen on, so nothing can pose as the proxy and read the URLs.
- DNS: under `strace -f` (connect, sendto, sendmsg), fetches to
  `dnsprobe-e3a.example.org` (http and https), a `<link rel=dns-prefetch>`
  and an `<a href>` to other probe names produced no connection to port 53
  (a `getent hosts` in the same container connects to `8.8.8.8:53`); the
  network process only connected to `127.0.0.1:1`.
- **Read-back of the proxy is not possible**: WebKitGTK 4.1 has only
  `webkit_website_data_manager_set_network_proxy_settings`, no getter. The
  spec's "applied and read back" needs another check on Linux; proposal:
  at start, one probe screen context (same builder) fetches
  `http://127.0.0.1:<port of a listener Ovra opens>/` from a page without
  CSP; screens are offered only if the listener sees nothing and the fetch
  fails. Or accept the setter (it cannot fail) and keep the version gate.
- With the spec's CSP the screen's `fetch` to loopback and the internet and
  an external `img` were all blocked by CSP before the network
  (`securitypolicyviolation` events `connect-src ...`, `img-src ...`).

### d. Custom protocol and IPC

- `register_asynchronous_uri_scheme_protocol("ovra-ext", ...)`:
  `ctx.webview_label()` was `ext-screen-1` for the screen's requests and
  `main` when Ovra's page fetched `ovra-ext://localhost/csv/test.html`;
  the handler answered 403 to `main` (the fetch failed).
- Response headers were applied: the CSP from the spec (with the source
  expression `ovra-ext://localhost/csv/` for `script-src` and friends)
  loaded `test.js` from the path and blocked everything else. Whether
  WebKitGTK honours `Permissions-Policy` was not checked (it likely
  ignores the header; harmless, the permission handler is the guard).
- IPC under `connect-src 'none'`: Tauri's `ipc-protocol.js` first
  `fetch`es `ipc://localhost/<cmd>`; CSP blocks it (violations
  `connect-src ipc://localhost/ext_ready`, `.../report`), the script sets
  `customProtocolIpcFailed` and resends through
  `window.ipc.postMessage` (a WebKit script message handler, outside CSP).
  `ext_ready` returned its value. Each page load shows a few violations
  (calls already in flight) before the fallback sticks. No need to add
  `ipc:` to `connect-src`. Bridge commands should not use
  `tauri::ipc::Channel` (its data fetch takes the same path; not tested).

### e. Navigation, downloads, new windows, permissions

- `on_navigation`: `https://example.com/`, `data:text/html,...` and
  `ovra-ext://localhost/other/index.html` were refused; `location.href`
  stayed on the screen's page.
- `on_download` returning `false`: a link with `download` to a file served
  with `Content-Disposition: attachment` produced only
  `DownloadEvent::Finished { path: None, success: false }` (no `Requested`
  event was seen) and nothing was written.
- `on_new_window` `Deny`: with WebKit's default
  (`javascript-can-open-windows-automatically` false) a scripted
  `window.open` returns `null` without reaching the handler; with the
  setting on (test only) the handler ran and `window.open` returned `null`.
- Permissions: geolocation reached the `permission-request` handler and was
  denied (`code 1 User denied Geolocation`); `Notification.requestPermission()`
  returned `denied` without a request; `navigator.clipboard.readText()`
  `NotAllowedError`; `getUserMedia` absent (media stream off).

## What this changes in E3 (proposals)

1. Linux placement needs the `GtkOverlay` reparenting (a.3) in `app/`,
   with the `gtk` crate, or screens wait for Tauri. Decide before E3b.
2. Each screen gets `data_directory(<data>/webview/ext-screens/<n>)`
   besides `incognito(true)` (a.4), deleted on close and emptied at start.
3. Linux proxy read-back: replace with the probe in c, or drop the
   read-back for WebKitGTK and say why in the spec.
4. Refusing proxy `127.0.0.1:1`, not a listener that answers.
5. Not checked: keyboard focus (Ovra's shortcuts while the screen has
   focus), a lingering network process per screen, `Permissions-Policy`,
   behaviour under Wayland (the spike ran on X11 through Xvfb).

## Linux E3 results (2026-12-05)

What step E3 built on the answers above, checked in the same container
(Xvfb, WebKitGTK 2.52.6, Tauri 2.12.7).

- **Placement.** `app/src/screens/linux.rs` moves the main webview into a
  `GtkOverlay` when the first screen opens and lays each screen on it
  with margins and a size request; a screenshot of the CSV table example
  opened at (20, 60, 600x400) showed the table exactly there and the main
  page whole around it. Hiding (`set_visible(false)`) is what the main
  window asks while anything of its page lies over the place.
- **Start-time checks.** Screens are offered only on WebKitGTK 2.52 or
  later and after a probe: a webview built as every screen is (own data
  folder, ephemeral, refusing proxy) loads a page of its own without
  Ovra's limits that fetches a listener of Ovra's on loopback. With the
  proxy the fetch failed and the listener heard nothing (screens on);
  with the proxy left out as a control, the listener heard the fetch and
  screens stayed off. `enable-webrtc` and `enable-media-stream` are set
  and read back for every screen; a screen whose read-back fails closes.
- **Order.** A screen is created on its extension's folder URL (an empty
  404 under the CSP), hardened in `with_webview`, then sent to its entry.
  In the runs the folder URL was never requested: the entry was the
  first load the protocol handler saw.
- **Security tests** (`tests/security/screens/run.py`, 51 checks): all
  held. Every other command, including `ovra_call` with a valid frame
  and `ovra_subscribe`, plugin commands and a forged
  `__TAURI_INTERNALS__` label, was refused by the ACL for webview
  `ext-screen-1`; a message forged to the IPC handler got no answer;
  `ext_ready` answered once, `ext_changed` on a viewer that does not
  write and links that are not plain https were refused; fetch (also to
  the screen's own path, `connect-src 'none'`), WebSocket, images,
  frames, prefetch links and `<a ping>` failed; navigation to loopback,
  another extension's path and `data:` stayed on the page; `window.open`
  returned null, `<a download>` wrote nothing; geolocation, camera,
  microphone, notifications and clipboard reads were denied;
  `document.referrer` was empty; the TCP and UDP listeners heard nothing.
  The screen's own script and image loaded.
- **Not covered.** DNS: `strace -f` around the app made the screen's
  web process stop reporting in this container, so lookups were not
  re-checked beyond the spike (c). Wayland: not run. Keyboard: a screen
  with focus keeps Ovra's shortcuts; Ctrl+S is forwarded to the main
  window as Save (read in the layout's first group), nothing else is.

## Checklist for macOS (WKWebView)

- [ ] `add_child` places and resizes the child (`build_as_child`, bounds
      should work); close frees its WebContent process.
- [ ] `incognito(true)` gives `WKWebsiteDataStore.nonPersistentDataStore`;
      check main's `localStorage`/cookies are not visible and the custom
      protocol and IPC still work (the a.4 trap is Linux-only by code, but
      confirm). `data_store_identifier` (macOS 14+) is the other option.
- [ ] Proxy: Tauri's `proxy_url` needs feature `macos-proxy` and uses
      `WKWebsiteDataStore.proxyConfigurations` (macOS 14+). Check it is set
      on the non-persistent store the child uses, read it back from
      `proxyConfigurations`, and that loopback, LAN and `wss:` go through
      it (`127.0.0.1:1`), with a page served without CSP.
- [ ] WebRTC: `RTCPeerConnection` exists in WKWebView by default. Find a
      switch (private `WKPreferences` keys such as `_webRTCEnabled` /
      `peerConnectionEnabled` would be private API) or confirm the proxy
      and CSP cover it; check STUN/UDP with `nettop` or a local STUN
      listener. If none works, screens stay off on macOS.
- [ ] `ovra-ext` handler sees `webview_label()`; CSP headers honoured;
      IPC works under `connect-src 'none'` (fallback to `postMessage`).
- [ ] Navigation, download (`WKDownload`), new window and media/geolocation
      permission refused; capability by webview refuses main's commands.

## Checklist for Windows (WebView2)

- [ ] `add_child` places, resizes and closes the child.
- [ ] The child gets its own environment: `data_directory` of its own
      (`<data>/webview/ext-screens/<n>`) and `incognito(true)` (InPrivate);
      check it is a separate browser process group from main's (Task
      Manager or `GetBrowserProcessId`). WebView2 refuses two environments
      with different options on one user data folder: confirm the error.
- [ ] Browser arguments for that environment only
      (`additional_browser_args`): `--proxy-server=127.0.0.1:1
      --proxy-bypass-list=<-loopback>` (loopback is bypassed by default) and
      `--force-webrtc-ip-handling-policy=disable_non_proxied_udp`; read the
      arguments back from the environment options, and test loopback, LAN,
      `wss:` and an `RTCPeerConnection` with a STUN server from a page
      served without CSP.
- [ ] Custom protocol is `http://ovra-ext.localhost/<id>/`: the handler sees
      the label, CSP applies, and `is_local_url` treats it as local.
- [ ] IPC under `connect-src 'none'` (fallback to `postMessage`).
- [ ] Navigation, download, new window and permission requests refused;
      capability by webview refuses main's commands.
