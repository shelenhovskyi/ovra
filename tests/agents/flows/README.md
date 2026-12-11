# Real flows

Runs the work people do in Ovra end to end, with the real `claude`: sample
projects, a scripted person who answers what Ovra puts in front of them, and
a record of every press, every screen that changed and every stall.

```
just flows                                  # every scenario, 3 at a time
just flows --only merge-dev,whats-new       # some of them
just flows --level edit_files --jobs 2      # new tasks at another access level
```

Opt-in only: it needs an Anthropic API key in `OVRA_TEST_API_KEY` (or
`ANTHROPIC_API_KEY`), which goes into the daemon's environment as
`ANTHROPIC_API_KEY` and nowhere else; a full run costs a few dollars and
takes 10 to 30 minutes. It is not part of `just test`, `just e2e` or the
time budgets.

- `fixtures.ts` makes a fresh world per scenario: `shoply-ios` (SwiftUI
  files, `main`/`dev`, a week of commits, a feature branch that conflicts
  with `dev`), `shoply-backend` (Python, tests), `shoply-docs` (broken
  links), a read-only Redmine CLI in `~/.claude/bin/redmine`, a sprint
  spec in `~/Downloads`, and a bare `origin` for each git project.
- `scenarios.ts`: what the person says, in which projects, at which access
  level, and what must be true on disk afterwards.
- `person.ts`: what the person does when something waits: Allow, pick the
  suggested option, Apply a setting an agent asks for, Keep, open a waiting
  row, answer the Coordinator when it asks back.
- `run.ts` writes `target/flows/<time>/<scenario>/`: `result.json` (presses,
  stalls, approvals that waited off screen, failed checks, cost, each
  task's level), numbered screenshots with the page's text, the daemon's
  events and each agent's transcript.

The person's presses are the measure: every one is a place where the
person had to act. Read `result.json` and the screenshots around each
press; a press that an agent could have avoided is a finding.

On Linux the sandbox (bubblewrap) is used when installed; to see what a Mac
with the sandbox off sees, run where `bwrap` is not installed.

## Routes

`just routes` plays the typical asks of `agents/evals/routes.jsonl` against
the Coordinator, through the protocol only, and grades what each came to
(`grade.ts`), never the steps taken: its route (answer, task, question back,
passed on to a task), words the reply must not hold (`without`) and facts
of the sample world it must state (`reply_has`, regular expressions). A
model answers differently each time, so `--runs 5` plays each case five
times and prints its pass rate with a 95% Wilson interval, and one for all;
two prompts differ only where their intervals do not overlap. Each play
runs in a new sample world and daemon, so a task an earlier play started
cannot change the next answer.

The graders are checked too: `agents/evals/graders.jsonl` holds recorded
Coordinator lines, right ones and deliberately wrong ones, each with the
verdict the graders must give it; `--self-check` (part of `just check`, no
daemon or key) fails when a grader passes a wrong one or fails a right one.
Add a line there with every new grader or field.
