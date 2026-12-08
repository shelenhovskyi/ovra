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
   **Keep all N** (Mod+Shift+K). Keep acts at once, as for any task (owner,
   2026-12-03: Undo takes it back); "Show changes" beside it opens the side
   on the first part not seen yet. Keep all keeps the parts in the order the side's part
   chips show them and stops at the first part that cannot be kept; what was
   kept stays kept. Discard discards every open part at once (owner,
   2026-12-05: Undo brings a copy's work back for a day, its copy stays
   that long). Ask for changes goes to the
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
   - The merge runs only after Keep's own checks that write nothing (an
     open item, a task kept in order, a commit message), and is bound to
     what the person reviewed at both ends: the reviewed fingerprint must
     match the snapshot that is merged, and Keep then checks the merged
     commit's fingerprint, so a write to the copy in between makes Keep
     refuse.
   - When the files do not merge (both sides changed the same lines, a
     binary file or a deletion on one side, the direct agent's undecided
     changes), nothing is written into the copy and Keep goes on as it
     always did: it copies the rest and leaves those files out. The bar
     names the cause: "Not copied ... because you kept docs's different
     version first: NOTES.md", with "Use the copy's version" and "Keep
     mine". This is the only point where the person is asked.
   - Amended 2026-12-08 (transcript review, item 2: "Use the copy's
     version" replaced the person's own edit): when Ovra's own Keep
     (`auto-keep.md`) or the lead's (`settle_review`) meets lines both
     sides changed, nothing is left out. Ovra brings the project's
     changes into the part's copy with git's conflict markers and tells
     the part's agent (resumed if stopped) to combine both sides and ask
     for review again. Keep is refused meanwhile, and any Keep waits
     until those files hold no conflict markers. When the agent cannot be
     resumed (no room for another agent), the item shows the clash and
     the note goes with the person's next comment. A person's own Keep
     still leaves those files out as above.
   - Not merged either: work already pushed (what came in would reach its
     pull request unseen), and protected files the person ticked (they
     land only as the person saw them).
   - A part whose changes the project already holds after the merge is
     kept with nothing left to copy.
   - Tasks of one agent in its own copy keep today's flow ("Bring in
     project changes" there is about the person's own edits).

## Not in this step

- Undo of a whole Keep all. Today only the project's latest keep can be
  undone (`end_other_keeps`); the parent offers Undo only when every kept
  part can still be undone, and then undoes them newest first. A parallel
  change makes keeps undoable until their files are committed, which turns
  this on.
- Unticking single parts in the parent's bar (SB-1 option b).
