# Export all and Import

Status: draft. The owner chose the route (idea 9b, option A, 2026-12-09:
spec first, then the app's normal Save and Open dialogs); the details below
await approval. Builds on the daily
backups (`crates/core/src/backup.rs`, `crates/store/src/backup.rs`).

## Problem

The daily backups keep Ovra's history safe on this computer. Moving to a
new computer, or keeping a copy elsewhere, means finding the data folder
and copying a database by hand. Settings > General > About gets
**Export all…** and **Import…** beside the backups line.

## The export file

One SQLite file, `ovra-YYYY-MM-DD.ovra` (UTC date): a `VACUUM INTO` copy of
the database (consistent while Ovra works, as backups are) with two tables
added to the copy:

- `export_manifest`: `format` (1), `ovra` (the version that made it),
  `made_ms`, `schema` (the database's `user_version`).
- `export_ui`: the UI's own preferences, every `localStorage` key that
  starts with `ovra.`, as written (themes `ovra.look`, key bindings
  `ovra.keys.prefs`, editor `ovra.editor.prefs`, agents `ovra.agents.prefs`,
  notices `ovra.notify.prefs`, layout and view keys). Agent templates,
  schedules, groups and per-project settings live in the database already.

Not a tar: one SQLite file needs no new dependency and no unpacking step
whose paths would need checking. It holds no keychain keys or secrets (they
are not in the database), no task copies or worktrees, no project files.
The Export dialog says so in one line.

The file is written to `<data dir>/exports` (only the user may read it, as
the database) and then handed on:

- Desktop: the system's Save dialog, opened by the app
  (`ovra_save_export`, `tauri-plugin-dialog`, already used for folders),
  copies it to the place chosen.
- Headless: the exports folder is shown (as backups are).

## Import

1. Desktop: **Import…** opens the system's Open dialog (`ovra_pick_import`,
   `.ovra` files); the app copies the file into `<data dir>/imports` and
   hands the page only its name, never a path. Headless: the file is dropped
   on the About section and sent over the socket (`info.receive_import`,
   45 MiB at most; larger files through the desktop app).
2. One confirmation, because it cannot be undone: "Import <file>? It adds
   what this Ovra lacks and changes nothing here." **Import** / **Cancel**.
3. The core makes a backup first, then merges. A file of a newer format or
   schema than this Ovra is refused; an older schema is migrated in the
   copy first. The file is opened with `trusted_schema` off and checked
   with `quick_check` before anything is read.

Merging never deletes or changes what is here; what is here wins:

- **Projects**: one whose id or folder is not here comes in, untrusted, with
  its view state. Its policy, allowlist and turned-on servers do not come
  in (they widen what agents may do; the person sets them again on the
  first run). Projects whose folder does not exist on this computer are
  listed after the import with **Locate…** (`projects.relocate`, a new
  `ProjectStore::relocate`), which points the project at another folder.
- **Settings**: agent templates, schedules (turned off) and per-project
  choices of imported projects are added where absent; accounts, agent
  paths and limits stay this computer's. Groups whose id is not here come in.
- **UI preferences**: keys not set here are set; the window reloads once to
  apply them, and the import's result is shown after the reload.
- **History** (tasks, conversations, the Coordinator's memory, review
  items): stage 2, below.

Running agents: the merge only adds rows that no running work reads, so it
does not wait for agents.

## Stage 2: history

Sessions and tasks are numbered per Ovra (`s12`, `t3`), so history from
another Ovra collides with this one's. Stage 2 brings it in only into an
Ovra with no history of its own (the new-computer case, where no agent can
be running), keeping the numbers, then loads it as a start does. Cut-off
work from the file is shown as stopped and never goes on by itself.
Renumbering history into an Ovra that has some is left for later.

## Protocol

`info.export {ui}` -> `info.exported {name}`; `info.show_exports`;
`info.receive_import {data}` -> `info.import_ready {name}`;
`info.import {name}` -> `info.imported {added, missing, ui}`;
`projects.relocate {id, root}` -> the project. Each in its own commit.

## Tests

Store, on temp dirs: an export holds the database, the manifest and the UI
keys; an import into a store with one shared project adds the others,
keeps the shared one as it was, leaves security settings out, refuses a
newer format, and lists missing folders. Core, on fakes: a backup is made
before the merge. UI: Export calls the dialog on desktop and shows the
folder in headless; Import confirms once and sets only absent keys.
