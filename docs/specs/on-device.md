# On the computer itself: dictation and a small model

Owner's pick of 2026-12-10 (items 4 and 6 of the modern-features list).
macOS 26 does two things on the Mac itself, offline and free:
SpeechAnalyzer turns speech into text, and Foundation Models is a small
language model. Ovra uses the first for dictation into message boxes and
the second to name tasks, which `claude` on Haiku did alone before and
which spent the person's plan.

## What the person sees

- A microphone beside Send in every message box (the Coordinator's box,
  the task's reply box), only where the computer can take dictation.
  Press, speak, press again. The words land where the caret was and
  change as the Mac hears better. Typing or sending stops it. The first
  press asks macOS for the microphone; when macOS says no, Ovra opens the
  Microphone list in System Settings and says what to do, in the box.
- The language is the keyboard's: with a Ukrainian layout Ovra listens for
  Ukrainian. SpeechTranscriber where it knows the language, else the
  transcriber system dictation uses. The first time for a language, macOS
  may download its speech model; the press waits for it.
- Tasks are named by the computer's own model first. A name in another
  language than the request, or a sentence instead of a name, goes to
  Claude as before, and so does every ask the model refuses (a language it
  lacks, its guardrails). Settings > Extras > **Name tasks on this
  computer** turns it off; it shows only where the model is ready (a Mac
  with Apple Intelligence on).

Elsewhere (Linux, Windows, an older macOS) nothing shows and nothing
changes.

## How it works

- `ondevice.*` (`crates/core/src/protocol/ondevice.rs`): `get`,
  `set_names`, `listen`, `stop`; events `heard` (everything heard so far)
  and `stopped`. The phone may not use it: its own keyboard dictates.
- `OnDevice` in `services.rs`; `ovra-ondevice` implements it with one
  Swift helper (`crates/ondevice/swift/helper.swift`) that `build.rs`
  compiles with the Mac's `swiftc` for macOS 26 and the crate embeds. Ovra
  writes it to `<data dir>/ondevice/` (again whenever it differs) and runs
  it per job: `can`, `name` (instructions, prompt and kinds as JSON on
  stdin; guided generation holds the kind to the list), `listen` (one JSON object per
  line; closing stdin stops it). A Swift build that fails only warns: the
  app builds without the two features.
- The helper is a child of Ovra, so macOS asks for the microphone in
  Ovra's name with the lines in `app/Info.plist`.
- Naming (`crates/core/src/agents/naming.rs`) gives the model its own
  instructions without an example name (on a Mac it handed Claude's
  example, "Fix the Safari export button", back for every request) and
  keeps its answer only if it passes the same checks as Claude's.

The task summaries the list shows are the agents' own words, so nothing
else moved to the model.
