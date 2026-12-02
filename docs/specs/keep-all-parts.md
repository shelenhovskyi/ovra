# Keep all parts of a split task

Status: implemented (2026-12-02). The owner picked option A of item 1 in the
persona round's variants page (`docs/ux-reviews/2026-12-02-people/`,
findings JUN-3, PM-3, PM-4, SR-9, SB-1, DES-5).

## Problem

A task the Coordinator split into parts gives each part its own copy of the
project and its own review. After the person keeps one part, the next part
whose files the first also changed shows "Your project changed since this
agent's copy was made", its main button becomes "Bring in project changes"
and Keep turns into "Keep anyway". The person changed nothing: their own
Keep a minute ago did. Three parts cost about ten actions, and the parent
task only says "3 parts wait for review" with a button to the first one.

## What changes

1. **One decision bar on the parent.** A split task's dock shows the decision
   bar for all its parts at once: Discard, Ask for changes and
   **Keep all N** (Mod+Shift+K). Keep waits until every part's changes were
   on screen, as for any task ("Show changes" opens the side on the first
   part not seen yet). Keep all keeps the parts in the order the side's part
   chips show them and stops at the first part that cannot be kept; what was
   kept stays kept. Discard discards every open part (a copy's discard
   cannot be undone, so it asks once). Ask for changes goes to the
   Coordinator through the task's own message box, not to one part.
   A part that needs its own decision (a check running or failed, protected
   files) makes the bar say so, as Keep all does for a task across several
   repositories; the person opens that part.

2. **Parts open to look.** A part's own page keeps its bar (Keep, Ask for
   changes, Discard) for deciding one part alone.

3. **Ovra merges the parts itself.** Keep of a part (alone or through Keep
   all) whose project moved on in its files first brings the project's
   changes into the part's copy, as `review.update` does, and keeps the
   result when the merge is clean. Only the files the part changed land in
   the project, merged with what is there now: the person's own earlier
   Keep of another part, and their edits, stay. `ReviewItem::behind` says
   `merges: true` for a part, so the UI shows no "Bring in project changes"
   and no "Keep anyway" there.
   - The fingerprint the person reviewed is checked before the merge, as
     always; the merge then changes only the base, and Keep copies from the
     merged snapshot.
   - Refused, with nothing written, when the merge has a real conflict
     (both sides changed the same lines), when a file cannot be merged line
     by line, while the direct agent's undecided changes are in the way,
     and for pushed work. The message names the files and, when the cause
     is another part the person kept, that part:
     "NOTES.md changed in the same place in docs, which you kept, and in
     this part." Only then does the part offer **Bring in and mark
     conflicts**, and the agent is asked to resolve them.
   - A part whose changes the project already holds after the merge is kept
     with nothing left to copy.
   - Tasks of one agent in its own copy keep today's flow ("Bring in
     project changes" there is about the person's own edits).

## Not in this step

- Undo of a whole Keep all. Today only the project's latest keep can be
  undone (`end_other_keeps`); the parent offers Undo only when every kept
  part can still be undone, and then undoes them newest first. A parallel
  change makes keeps undoable until their files are committed, which turns
  this on.
- Unticking single parts in the parent's bar (SB-1 option b).
