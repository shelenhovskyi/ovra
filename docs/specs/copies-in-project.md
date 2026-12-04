# Task copies inside the project

Status: approved by the owner 2026-12-04; first part
built: items 1, 3, 4, 6, 7 (protected path, `git clean -x`), 8. Not yet:
item 5 (language server exclude settings), item 9 (the setting; copies go
into the project whenever they can). Changes
`docs/specs/orchestration.md` ("Worktrees live under Ovra's data
directory") and amends ADR 0005.

## Problem

Every task's copy of a project lives in Ovra's data folder
(`~/Library/Application Support/dev.ovra.app/worktrees/<project>/<task>/<part>`).
The person sees that folder grow (5.5 GB on 2026-12-04) with no link to
the projects that made it, and cannot find, open or remove a copy from
Finder next to its project. The owner wants copies inside their project.

Moving them saves no bytes: the clean-up in `docs/specs/worktree-setup.md`
("Disk use", "Clean-up") does that. This spec is about where copies live.

## Design

1. **Where.** A new copy goes to `<project>/.ovra-copies/<task>/<part>`,
   on the same branch names as now. Copies of linked repositories
   (`docs/specs/multi-repo.md`) go to each repository's own folder. The
   copy made ahead goes to `<project>/.ovra-copies/ready/<n>`. Over SSH
   the remote core does the same on the remote machine.
2. **Existing copies stay.** Tasks keep the absolute path they have; the
   old folder empties as their tasks end. The copy made ahead is remade in
   the new place.
3. **Git.** Ovra adds `/.ovra-copies/` to the repository's
   `.git/info/exclude` (never `.gitignore`, so nothing is committed and the
   person's files do not change), before the first copy is made. The main
   checkout's `git status` does not list them. A nested worktree is normal
   for git.
4. **Ovra's own views.** The file tree, search, quick open, the watcher and
   the git panel of the main checkout skip `.ovra-copies` whatever the
   person's "show ignored files" says; the watcher drops its events early,
   as an agent's build there writes thousands of files.
5. **Language servers and other tools.** Ovra's language servers get the
   folder in their exclude settings where a server has one
   (`files.exclude`-like options, rust-analyzer `files.excludeDirs`,
   tsserver `exclude`). Tools Ovra does not run (Xcode, an editor the
   person opens) see a hidden dot folder; most skip those. Known gap: a
   `tsconfig.json` with `include: ["**/*"]` and no `exclude` reads the
   copies; the Settings line names it when Ovra finds one.
6. **macOS indexing and backups.** Ovra puts an empty
   `.metadata_never_index` in the folder (Spotlight) and marks it excluded
   from Time Machine (`com.apple.metadata:com_apple_backup_excludeItem`,
   what `tmutil addexclusion` sets). A project in iCloud Drive, Dropbox,
   OneDrive or Google Drive keeps its copies in Ovra's data folder, as
   syncing gigabytes of builds is worse than the old place; Settings says
   why.
7. **Safety (tightening).** The project folder is a direct session's work
   folder, so it could write into every task's copy. For direct sessions
   and the Coordinator, `.ovra-copies` becomes a protected path on every
   platform: no writes there (Seatbelt deny, bubblewrap read-only bind,
   the Windows write-restricted token), and a command that names it asks,
   as for `.ovra/`. `git clean` with `-x` or `-X` in the main checkout
   always asks, since it would delete every copy. A worker keeps exactly
   what it has now: its own copy as its work folder. Reading other copies
   stays allowed (the same project's files). Reviewed by an independent
   reviewer agent before it lands.
8. **Leftovers.** "Copies left behind" lists folders under both places.
   Removing a project from Ovra discards its copy made ahead and leaves
   task copies that hold work, as today.
9. **Setting.** Settings > General > Copies has "Where copies live": In
   the project (default) or In Ovra's data folder. It applies to new
   copies.

## Not in scope

- Moving existing copies (paths are recorded in tasks, sessions and
  sandboxes; they empty on their own).
- A folder on another disk.

## Work

About three days in five commits: core path choice and setting; worktree
crate (exclude file, Spotlight and Time Machine marks, sync-folder check);
fs-index, search and LSP exclusion; sandbox and policy protection on three
platforms (security review); leftovers, docs, ADR 0005 amendment.
