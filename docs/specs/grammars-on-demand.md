# Grammars on demand

Status: built (2026-12-10). Owner took item 13 of the 2026-12-10 list.

## Why

Tree-sitter grammars were 29 MB of the UI's 36 MB. Most people never open a
C# or Kotlin file, so the large grammars no longer ship with Ovra: each is
fetched the first time a file of that language opens, like Zed's language
extensions.

## What

- Built in: every grammar under 1 MB, plus Rust, TypeScript and TSX.
- Fetched on first use: Bash, C++, C#, Kotlin, PHP, Ruby and Swift (about
  23 MB). `languages/downloads.json` pins each one: SHA-256, exact size and
  two HTTPS sources that serve the same bytes (jsDelivr first, then unpkg or
  GitHub for the two built here).
- The pins are compiled into the core (`crates/core/src/grammars.rs`). The UI
  asks `grammars.get { file }` with the name a language gives; a name outside
  the pins is refused, so no front end can make the core fetch anything else.
- The `PinnedFiles` service (`crates/ext-host/src/pinned.rs`) keeps each file
  in `<data>/grammars/<sha256>`; a kept copy that no longer matches is fetched
  again. It speaks HTTPS only, checks certificates with the system's verifier, goes
  through the proxy in `HTTPS_PROXY` when one is set, and reads no more than the pinned size. The core checks the hash again before
  it hands the bytes to the editor.
- While a grammar is on its way, or offline, the file shows as plain text;
  the next open tries again. Nothing asks the person.
- Settings > Access, "What leaves this computer", says that Ovra fetches
  them and from where: the sources learn the computer's IP address and
  which of these languages it opened, nothing else.
- e2e runs never fetch: the daemon built with `fake-agent` has none.

## Not extensions

These are Ovra's own assets, pinned in the repository, not extension
downloads: ADR 0031's "no marketplace, no downloads" for extensions still
holds. The fetch code lives in `ovra-ext-host` only because that crate
already owns Ovra's data-folder files; it fetches nothing but the pins.

## Bumping a grammar

Change its version in `ui/package.json`, then put the new size and hash in
`languages/downloads.json` and move its URLs to the new version.
`ui/src/editor/languages.test.ts` fails with the values to use until the pin
matches the file the tests check.
