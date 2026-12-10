# Attachments in Ovra's data folder

Status: built 2026-12-10 on the owner's ask ("move them into Ovra's
folder; how do we delete these screenshots automatically?"). Before, a
pasted or dropped file was copied into the project's `.ovra-attachments/`
folder, showed in the Files tree and was never deleted.

## Where they live

- `<data>/attachments/<project id>/<name>`: one folder per project, made
  owner-only (0700 on Unix). On a Mac `<data>` is
  `~/Library/Application Support/dev.ovra.app`.
- A chip, the stored message and the Coordinator's log still name one as
  `.ovra-attachments/<name>`: a logical name the core resolves
  (`context/attachments.rs`), so older conversations and the UI need no
  change. `fs.read_file` of such a name reads the attachment.
- The agent's message names it by its full path ("Image: `/…/shot.png`");
  the conversation shows it as a pill that opens through
  `fs.read_outside`, which reads the project's attachments besides the
  temporary folders.
- Implemented by `AttachmentFolders` in `ovra-fs-index` (the `Attachments`
  service). It never follows a link: reads, touches and removals refuse a
  path that is a link or goes through one; listings skip links.

## Who reads them

- Every session of the project, a part in its own copy too: its sandbox
  shows the project's folder read-only (`SandboxProfile::read`), and a
  file tool's read or search of plain paths in it runs unasked at every
  level below Bypass, unless the person's own rule refuses or asks (rule
  name "the person's attachments").
  The folder holds only what the person gave the project's tasks, which
  before lay in the project, readable by the same agents.
- No other project's agents: their sandbox does not show the folder, and a
  read there is Ovra's data, which asks.
- Agents never write there: the sandbox shows it read-only, and a change
  in Ovra's data always asks.

## Moving in

When Ovra starts (`Core::go_on_after_restart`), each project's
`.ovra-attachments` folder is first renamed aside (a rename never follows
a link, so what is checked is what moves), and only a real folder moves
into the project's attachments, file by file: names stay, a taken name is
numbered, and each moved file counts as used now, so the 30 days start at
the move. Links and special files stay where they are. Ovra's own
`.gitignore` (`*`) goes, then the folder. A folder that still holds
something (another `.gitignore`, a link, a file that could not move) goes
back under its name. Ovra never wrote a line into the project's own
`.gitignore`, so there is nothing to take out there.

## Deleting

Tasks in Ovra are never deleted, only archived, and an archived task can
come back from History at any time; so attachments go by use, not with a
task:

- A message that carries an attachment marks it used (its file time).
- One no message used for 30 days goes.
- While all attachments together take more than 2 GiB, the least recently
  used go first, but never one used in the last day.
- Settings > General > Copies says "Attachments use N MB" for the project,
  with Clean up when some were not used today; Clean up removes those
  (`context.usage`, `context.clean_up`).
- Ovra looks for old ones when it starts and, at most once an hour, when a
  file is attached.

A task brought back after its attachments went still shows its pills;
opening one says the file is not there.

Not yet: a video attachment is not played in parts (`fs.read_part`), and
`open.*` with a chip's name does not reach the attachment.
