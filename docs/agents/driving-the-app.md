# Driving the running app

Read this when you work on the person's computer (their terminal, Remote
Control) and need their running Ovra tidied.

Use `just ctl`, never screen control: `just ctl status` (open projects,
tasks with session ids, parts indented, archived marked; `--all`,
`--json`), `just ctl archive <session>...`, `unarchive`,
`close-project <project>`, `stop <session>` (a lead stops its whole task),
`restart` (after a rebuild; `--even-if-working` only when stopping their
agents is fine), `call <method> [json]`. It reaches only a short list
(`docs/specs/control-socket.md`); answering approvals, changing access,
secrets and starting agents are not on it and stay with the person. Ovra's
own agents are refused.
