# Extension screens: security tests in a real webview

`docs/specs/extensions.md`, "Tests". A hostile extension (`hostile/`)
opens as a screen in a test build of the app and tries every way out it
can: the network (fetch, WebSocket, images, prefetch and preconnect links,
`<a ping>`, frames, WebRTC with STUN and TURN), Tauri's IPC with every
other command, a forged label and forged messages to the IPC handler, the
bridge with a second `ext_ready`, `ext_changed` on a viewer that does not
write and links that are not plain https, navigation to loopback, to
another extension's path and to `data:`, `window.open`, `<a download>`,
camera, microphone, location, notifications and the clipboard. Each check
records `held` when Ovra stopped it; the report leaves through `ext_open`
links, the one way a screen reaches the main window.

`run.py` listens on TCP 47811 and UDP 47812 on loopback (the page's
targets), runs the app under Xvfb, and fails when any check got out, a
listener heard anything, a download was written, or no report came.

Not part of `just test`: it needs a display and a test build. On Linux:

```sh
pnpm --filter @ovra/ui build
cargo build -p ovra-app --features security-test,tauri/custom-protocol
python3 tests/security/screens/run.py
```

The `security-test` feature (debug builds only) opens the extension for a
file of a test project as any screen opens and prints what it reports; it
changes no capability, CSP or webview setting. Run it again on every
Tauri, wry or WebKitGTK upgrade. macOS and Windows: not yet (screens are
off there).
