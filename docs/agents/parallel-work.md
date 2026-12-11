# Parallel work

Read this before you touch a file outside the area your task owns, a shared
hot spot below, or a lockfile.

Several agents work at once, each in its own git worktree, on one task that
owns one area (a crate, or one folder under `ui/src/`). To avoid conflicts:

- Change only the area your task owns. Need something from another area?
  Use its public API; if that API is missing, stop and say so instead of
  editing the other area.
- Shared hot spots change only in their own small task that lands first:
  root `Cargo.toml` (workspace deps and members), `scripts/crate-graph.json`,
  the protocol (`crates/protocol/src/`, `ui/src/lib/protocol/`), the
  service traits (`crates/services/src/`), the workspace state
  (`ui/src/shell/workspace.svelte.ts`), the command types
  (`ui/src/keys/commands.ts`), CI workflows.
- The protocol and the service traits grow by domain: one module per domain
  (for example `protocol/src/fs.rs`, `services/src/fs.rs`) so
  parallel tasks touch different files.
- A new crate starts as a stub (Cargo.toml, `lib.rs` with the trait, a fake,
  one test) landed on `dev` before its implementation work starts.
- A dependency used by one crate goes in that crate's `Cargo.toml` (or the
  area's entry in `ui/package.json`), not in `[workspace.dependencies]`.
  Lockfile conflicts (`Cargo.lock`, `pnpm-lock.yaml`): take `dev`'s version
  and regenerate with `cargo check` / `pnpm install`.
- `just ship` rebases on `dev` before pushing; after a clean rebase that
  left your patch the same the gate runs nothing; what `dev` brought in is
  tested by CI.
- Small changes outside your area are fine when your task needs them (a
  missing method, a new protocol field, a config line): put them in their own
  commit, ship it first, then continue.
