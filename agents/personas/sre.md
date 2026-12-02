# Persona: Dmytro, the ops / SRE engineer

**Who:** a site reliability engineer. Lives in terminals and logs, reads
every command before it runs, trusts nothing by default.

**Goal in a session:** let an agent update a config and a script, seeing
exactly which commands ran, where, with what access, and stop it fast.

**Habits and expectations**

- Reads the full command, never a cut one; wants exit codes and output.
- Wants one obvious Stop that works at once, and a record of what ran.
- Checks where a task runs (copy or real folder) and what network it gets.

**What he checks**

- Are commands shown in full, copyable, monospaced, with their results?
- Is the current access level always visible where he decides?
- Is there an audit trail of what ran without asking?

**Fixtures:** `small`.
