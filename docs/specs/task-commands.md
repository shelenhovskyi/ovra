# `/` commands, task templates and the model picker

Status: built 2026-11-27. The owner took it from the improvement list
(2026-11-27, item 10) with "take all"; like the other secondary features it
must not take room in the task form until the person asks for it.

## Problem

People repeat the same task texts ("Review the diff for bugs", "Write tests
for …") and the project already has commands and skills for its agents
(`.claude/commands`, `.claude/skills`), but the task box offers neither:
the person types them from memory. And every Claude session runs the
account's default model, although a quick question needs no Opus and a hard
one may.

## Design

1. **`/` at the start of a message box** (the new-task box and the reply
   box) opens a menu above the field, like the `@` menu. It filters as the
   person types (`/rev`), Up/Down move, Enter or Tab picks, Escape closes
   and leaves the text as typed. `/` anywhere else is plain text (paths,
   fractions), and so is a `/` after the menu was closed until the box is
   empty again.
2. **What it lists**, in this order:
   - the person's **templates**, by name; picking one puts the template's
     text in place of the typed `/query`;
   - the project's **commands and skills** from `catalog.list` that Claude
     loads in Ovra (`loads` is not `not_in_ovra`), by name with their
     description; picking one puts `/name ` in the box, which Claude runs
     as its own command. Ones that load only in a trusted project say so.
     Only offered while the box's agent is Claude.
   - **Claude's own commands** that work in Ovra (2026-12-02, after the
     owner asked where `/clear` was), checked against `claude -p` with
     stream-json on Claude Code 2.1.334. Only while the box's agent is
     Claude:
     - in a task's reply box they go to Claude as typed: `/clear` (a new
       conversation; the transcript shows "New conversation" and a
       later resume or side question continues the new one), `/compact`,
       `/context`, `/model <fable|opus|sonnet|haiku|default>` and
       `/effort <low|medium|high>` (for the running process only),
       `/init`, `/security-review`, and `/cost` only while usage displays
       are on (Settings > Extras > Resource usage);
     - in the new-task box only the ones that make sense before a
       conversation: `/init`, `/security-review`, and `/model`, which Ovra
       does itself: it sets this task's model (the chip shows even with the
       model picker off) and leaves the box;
     - after `/model ` or `/effort ` the menu lists the words.
       Claude reports the commands it knows when a session starts (its
       `system/init`, without `terminal_slash_commands`); the session passport
       keeps them, and the reply box adds the ones not listed already, so the
       account's own commands (`~/.claude/commands`), plugins' commands and
       newer built-ins show too. Interactive ones (`/config`, `/login`,
       `/help`, `/doctor`, ...) and ones Ovra has its own place for
       (`/rename`, `/mcp`, `/agents`, `/resume`, ...) stay out.
   - while the person has no templates, a last line under the list, not a
     row: "No templates yet · Make one…", which opens Settings > Extras
     where they are made.
   - Each row is one line, no icon: the name, then what it does in quieter
     text; the highlighted row shows its whole description, up to three lines.
3. **Templates** are the person's own: a name and a text, kept in the
   page's storage with the other agent preferences (`agentPrefs.templates`),
   for every project. Settings > Extras > Task templates lists them, renames,
   edits and deletes them, and adds new ones. No variables or per-project
   templates: project commands already cover what a team shares.
4. **Run settings.** For Claude, one button by Start (sliders icon, or what
   differs from the default, such as "Opus · high") opens the plan's use,
   the model ("Default", "Opus", "Sonnet", "Haiku"), the effort and, with
   several accounts, the account one press deeper (owner's pick, 2026-12-04;
   it replaced the opt-in model picker and the account chip). "Default" sends
   nothing, so the account's own choice stays in charge; a chosen effort goes
   as the task's fixed level. The choice stays for the next task, while a
   model typed with `/model` is for one task.
   Effort, context and the Coordinator's own picks: `docs/specs/model-effort.md`.
5. **Core.** `agents.start` and `orchestration.start` take an optional
   `model` (`opus`, `sonnet` or `haiku`; nothing else parses). A session
   keeps it in `SessionInfo.model`, so a resume or a queued start uses it,
   and a coordinator's workers use their coordinator's. The runtime passes
   it to `claude` as `--model <alias>`. A model for another provider is
   refused (`bad_request`) until an ACP agent reports models.
6. **A command runs where it starts.** A new task whose text starts with a
   Claude command the menu offers runs as one agent, not through the
   Coordinator, which would only read the words; the "How it runs" chip
   says so while the text starts with one.

## Not done

- The model picker in Focus mode's task box: it starts with the default.
- Saving the box's text as a template from the task form; for now
  templates are made in Settings.
- The account's own commands and skills (`~/.claude`) in the new-task box:
  no session has reported them there yet.
- `/model` and `/effort` in a reply last for the running process: a resume
  starts with the task's model again.
- Models of Gemini and Codex, and full model ids instead of aliases.
