# 0044. Signed updates in the background

- Status: accepted
- Date: 2026-12-10

## Context

The owner took background updates with Stable and Beta channels
(2026-12-10). Until now Ovra had no releases and no updater
(`docs/roadmap-next.md`). An updater is a way to run new code on the
person's computer, so who can make that code, and which version it is,
must be settled before it exists.

## Decision

- `tauri-plugin-updater`, used from Rust only: the window gets no updater
  permission. Each artifact is signed with the owner's minisign key; the
  public key is in the repository (`app/updater.pub`). The plugin refuses an
  artifact whose signature does not verify.
- `requireSignedVersion` is on from the first release, so the version an
  update file announces must be the version the signature names: a changed
  feed cannot pair a new number with an old build. Only newer versions
  install.
- Feeds and artifacts come from the repository's GitHub releases over
  HTTPS; the release job, run on a version tag, is the only writer.
- Only builds the release job makes update themselves (the build carries
  its channel and the key); a build from source never does.
- The core owns the policy (when to look, the channel, refusing the phone
  and agents); the app only checks, downloads, installs and restarts
  through an `Updates` service trait.
- A downloaded build is installed only when the person presses Restart to
  update, and only while no agent works: pressed during work, it waits
  until nothing runs.

## Consequences

- Losing the private key means one manual reinstall for everyone; leaking
  it means anyone with control of the feed can ship code. The key lives
  only in the repository's secrets.
- macOS builds need the owner's Developer ID and notarization to open
  without Gatekeeper's block; Windows builds without a certificate warn in
  SmartScreen. Both are the owner's steps (`docs/specs/updates.md`).
- An update can wait long on a computer where agents always work; the
  button says so ("Updates when agents finish").
