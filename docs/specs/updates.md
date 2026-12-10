# Updates in the background

Owner's pick (2026-12-10, items 10 and 12 of the modern-features list):
Ovra updates itself in the background, from a Stable or a Beta channel,
and says what is new after an update. ADR 0044 records the trust model.

Nothing here runs until there is a release: a build from source never
updates itself, and the release job needs the owner's keys ("Owner's
hands" below).

## Behaviour

- **Nothing to do.** A release build looks for a newer build on its
  channel a minute after start and then every six hours, downloads it in
  the background and checks its signature. No question, no progress bar.
- **Ready.** When a verified build is waiting, the window's top bar shows
  one quiet button, **Restart to update**; its tooltip names the version.
  Nothing else changes; the person restarts when it suits them. Quitting
  Ovra in any other way leaves the downloaded build unused: it is
  installed only by the press, so a quit never turns into an install the
  person did not ask for.
- **Agents never stop for an update.** Pressed while an agent works (or
  its command runs in the background), the button becomes **Updates when
  agents finish**, and Ovra installs and restarts once nothing runs
  (`update::sessions_changed`). With the core in a background process
  (ADR 0040, `background-core.md`), the restart will go through its
  `restart_for_update` hook; until then a core in a process of its own
  (Linux today) has no updater and the window offers none.
- **Restart.** The press saves unsaved editor text to drafts (as a reload
  does), installs the build and starts Ovra again.
- **What's new.** After the first start on a new version, the top bar
  shows **What's new in 0.3.0** once, in the place of Restart to update.
  It opens the release's notes (Markdown) in a small popover; closing it,
  or any press elsewhere after it was opened, marks it seen. A person who
  never opens it sees it until the next version: it is one quiet button,
  not a toast.
- **Settings > General > Updates**, shown only in a release build: the
  channel (**Stable** / **Beta**), the version, when Ovra last looked and
  **Check now**. A failed check says why there, in one line ("Could not
  reach github.com"); the top bar never shows failures. Beta's tooltip:
  "Earlier builds, a few days before Stable. Going back to Stable waits for
  a Stable build newer than this one."
- **Never older.** Ovra installs only a build newer than itself, and only
  when the signed artifact names that version (`requireSignedVersion`):
  a changed update file cannot pair a new version number with an old
  build. Switching from Beta to Stable therefore waits for a newer Stable.
- **Only the person at this computer.** The phone and agents cannot check,
  install, restart or switch the channel; `update.*` requests from them
  are refused like `setup.*` requests.

## How

- Core: `update.*` (`protocol/update.rs`, `update.rs`), the `Updates`
  service trait with a fake. The core keeps the state, the channel
  (`<data dir>/update-channel`), the last version started
  (`<data dir>/version-seen`), the timer and the refusals. Headless mode and
  the daemon have no `Updates`: `update.get` answers `available: false`.
- App: `app/src/updates.rs` implements `Updates` with
  `tauri-plugin-updater` from Rust only; the window gets no updater
  permission (capabilities unchanged). The public key is
  `app/updater.pub`; the channel the build came from is
  `OVRA_RELEASE_CHANNEL`, set only by the release job. Without both, the
  build has no `Updates`.
- Feeds: `https://github.com/shelenhovskyi/ovra/releases/download/channels/stable.json`
  and `.../beta.json`, assets of one fixed release `channels` that the
  release job rewrites. Artifacts are assets of each version's own release.
- Release job (`.github/workflows/release.yml`): a tag `v0.3.0` releases to
  Stable, `v0.3.0-beta.1` to Beta. It checks that the tag matches
  `app/tauri.conf.json`'s version and that `docs/releases/<version>.md`
  exists (the notes) and that the tagged commit is on `main`, builds macOS (universal), Windows and Linux
  (AppImage) with updater artifacts signed by the minisign key, signs and
  notarizes the macOS build when Apple's secrets exist, publishes the
  version's release, then rewrites the channel's feed. A Stable release
  also rewrites Beta's feed when it is newer, so Beta never stays behind.

## Owner's hands

1. Make the update key: `pnpm exec tauri signer generate -w ovra-updater.key`.
   Commit the public key as `app/updater.pub`. Make the GitHub environment
   `release` (Settings > Environments), limit it to tags `v*`, and put the
   private key and its password there as `TAURI_SIGNING_PRIVATE_KEY` and
   `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`; Apple's secrets below go there
   too. Losing the private key means
   people must reinstall by hand once.
2. Apple Developer ID (paid membership): `release` secrets `APPLE_CERTIFICATE`
   (base64 .p12), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`,
   `APPLE_ID`, `APPLE_PASSWORD` (app-specific), `APPLE_TEAM_ID`. Without
   them the macOS build is ad-hoc signed and Gatekeeper blocks it.
3. Windows code signing (a certificate or Azure Trusted Signing): without
   it the build works and updates, but SmartScreen warns on first install.
4. Before the first real release, push a test tag on a fork to see the
   job through once (signing has not run yet anywhere).
5. Say when the first release may go out; until then README keeps "no
   releases yet".

## Not now

- Delta updates, UI hot swap (items 14, 15: not taken).
