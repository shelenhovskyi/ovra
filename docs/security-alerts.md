# Security alerts

Once a week an agent goes through every security finding for this repository,
fixes what it can and records here what it accepts. A finding that
is neither fixed nor listed below is a new one.

## Sources

| Source                        | Where the agent reads it                                                                                                            |
| ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| CodeQL (Rust, JS/TS, Actions) | Log of the "List findings" step of the latest scheduled `Security` run. Agents cannot read the code scanning API.                   |
| OpenSSF Scorecard             | `https://api.securityscorecards.dev/projects/github.com/shelenhovskyi/ovra` (published results, refreshed on every push to `main`). |
| RustSec advisories            | `cargo deny check advisories` (`unmaintained` and `unsound` count anywhere in the graph).                                           |
| npm advisories                | `pnpm audit --prod --audit-level high`.                                                                                             |
| Workflow audit                | zizmor job in `Security`.                                                                                                           |

Dependency updates come from Renovate (`renovate.json`). Dependabot alerts are
on, but agents cannot read their API either; Scorecard's Vulnerabilities check
(OSV over `Cargo.lock` and `pnpm-lock.yaml`) covers the same advisories.

## How a pass works

1. Read every source above.
2. Fix each finding that has a fix: update the dependency, change the code or
   the workflow. Commit with Conventional Commits and land it with
   `just ship`.
3. A finding with no fix, or a false positive, goes in the table below with
   the reason and the condition for revisiting it. A RustSec one also goes in
   `deny.toml` `[advisories] ignore` with the same reason.
4. Remove rows whose finding is gone. `cargo deny` warns about an ignore that
   no longer matches.
5. Ask the owner only when a fix would weaken security or needs an
   architecture change (see `CLAUDE.md`).

## Accepted findings

| Finding                                                                                                     | Source             | Why it is accepted                                                                                                                                                                                       | Revisit when                                             |
| ----------------------------------------------------------------------------------------------------------- | ------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| RUSTSEC-2024-0429, `glib` 0.18 unsound `VariantStrIter`                                                     | RustSec, Scorecard | Comes from Tauri's GTK 3 stack on Linux. Ovra never calls `VariantStrIter`.                                                                                                                              | Tauri moves to gtk-rs 0.20 or later.                     |
| RUSTSEC-2024-0370, `proc-macro-error` unmaintained                                                          | RustSec, Scorecard | Build-time macro through `glib-macros` 0.18 (same stack).                                                                                                                                                | Same as above.                                           |
| RUSTSEC-2026-0370/0371/0372, `zvariant`, `zbus_names`, `zvariant_derive` unmaintained                       | RustSec, Scorecard | Merged into `zbus` 6. They come from `zbus` 5 in `zbus-secret-service-keyring-store` 1.0.1 (`ovra-secrets`, Linux), its latest release.                                                                  | The keyring store moves to `zbus` 6.                     |
| RUSTSEC-2026-0543, `chrono` unmaintained                                                                    | Scorecard          | False positive: `chrono` is only an optional dependency of `serde_with` that nothing enables. It is in `Cargo.lock` but never compiled (`cargo tree --workspace -i chrono --target all` prints nothing). | It shows up in `cargo tree`.                             |
| CodeQL `rust/hard-coded-cryptographic-value`, `crates/remote/src/push/crypto.rs` (`encrypt`)                | CodeQL             | False positive: the salt starts as `[0u8; 16]` and is filled by `SystemRandom` before use.                                                                                                               | The salt stops coming from `rng.fill`.                   |
| CodeQL `rust/cleartext-logging`, `crates/core/src/catalog/tests.rs` (secrets test)                          | CodeQL             | False positive: test data; the assertion message names a fake secret the test checks is hidden.                                                                                                          | Never.                                                   |
| CodeQL `js/unvalidated-dynamic-method-call`, `tests/e2e/specs/phone-app.spec.ts` (`desktop`)                | CodeQL             | False positive: `waiting.get(frame.id)` is a `Map` lookup of callbacks the test registered, not a property access; e2e test code only.                                                                   | Never.                                                   |
| CodeQL `rust/cleartext-logging`, `crates/core/src/simulator/tests.rs` (simulator test)                      | CodeQL             | False positive: test assertion messages over fake simulator data; nothing real is logged.                                                                                                                | Never.                                                   |
| CodeQL `rust/access-invalid-pointer`, `crates/sandbox-windows/src/win/acl.rs` (ACE loop)                    | CodeQL             | False positive: the DACL is checked for null, each ACE pointer comes from a successful `GetAce` on it, and all reads happen before `LocalFree(descriptor)`.                                              | The descriptor is freed before the loop.                 |
| CodeQL `js/xss-through-dom`, `ui/src/agents/markdown.ts` (`fileChips`)                                      | CodeQL             | False positive: the text goes into `setAttribute` and text nodes, never HTML; `FILE_PATH` rejects any `scheme:` and allows only `[\w.@+-/~]`, so the `href` cannot be a script URL.                      | `FILE_PATH` loosens or the chip uses `innerHTML`.        |
| CodeQL `js/functionality-from-untrusted-source`, `tests/security/screens/hostile/view/attack.js`            | CodeQL             | False positive: a deliberately hostile fixture that tries a plain-HTTP iframe to prove the sandbox blocks it.                                                                                            | Never.                                                   |
| CodeQL `rust/hard-coded-cryptographic-value`, `crates/core/src/browser/tests/secret.rs`                     | CodeQL             | False positive: fake passwords in tests of password-field handling.                                                                                                                                      | Never.                                                   |
| CodeQL `rust/cleartext-storage-database`, `crates/db/src/lite.rs` (`run_now`)                               | CodeQL             | False positive: the database tool runs the person's own SQL on their own database; the "secret" source is the protocol's generic `From` into `Event::Secrets`, which never reaches this query.           | Secret values are written to a database.                 |
| CodeQL `js/incomplete-sanitization`, `ui/src/agents/copy.ts` (`table`)                                      | CodeQL             | False positive: copying gives back the Markdown the agent wrote; `\|` undoes the renderer's pipe unescape. Doubling backslashes would corrupt code spans such as Windows paths.                          | The copy stops round-tripping the source.                |
| CodeQL `js/incomplete-hostname-regexp`, `ui/src/kit/secrets.test.ts`                                        | CodeQL             | False positive: a URL in test input text, not a pattern that checks hosts.                                                                                                                               | Never.                                                   |
| npm `css-what` < 8.1 (GHSA-2xp8-p559-r942, GHSA-4x64-245j-54h4, GHSA-9j36-46c5-8qff)                        | Scorecard          | Site build only (`astro` > `svgo` 4.1 > `css-select` 6, which needs `css-what` 7); it parses our own SVGs at build time and never ships.                                                                 | `svgo` moves to `css-select` 7.                          |
| Pinned-Dependencies: `npm install -g @anthropic-ai/claude-code@$VERSION` in `.github/workflows/nightly.yml` | Scorecard          | The nightly live-agent run installs the exact CLI version it tests; npm cannot pin a global install by hash.                                                                                             | Never.                                                   |
| Token-Permissions: `contents: write` in `.github/workflows/release.yml` `publish`                           | Scorecard          | The publish job creates the GitHub release; the permission is on that job only.                                                                                                                          | Never.                                                   |
| Binary-Artifacts: `languages/{kotlin,swift}/tree-sitter-*.wasm`                                             | Scorecard          | Grammars built from source as `languages/README.md` describes, since those projects publish no `.wasm`.                                                                                                  | The grammars publish their own `.wasm`.                  |
| Pinned-Dependencies: `npm install -g pnpm@10` in `scripts/cloud-setup.sh`                                   | Scorecard          | Fallback for containers without corepack; dev setup only, never in CI or releases. npm cannot pin a global install by hash.                                                                              | The script runs in CI or a release build.                |
| Code-Review, Branch-Protection, Maintained, Contributors, Fuzzing, CII-Best-Practices                       | Scorecard          | Project setup, not code: one owner, work lands through `dev` without pull requests, the repository is new.                                                                                               | Pull requests, external contributors or a first release. |
