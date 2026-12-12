import { expect, describe as group, it } from "vitest";
import type { AuditEvent } from "../lib/protocol";
import { describe, shows, toolLabel, when } from "./describe";
import { bash, entry } from "./fake-audit";

const line = (event: AuditEvent) => describe(entry(1, event));

group("describe", () => {
  it("says who decided a tool call and what it was", () => {
    expect(line(bash(true))).toEqual({
      title: "Allowed Bash",
      detail: "Allowed by a person.",
      input: "ls",
      raw: '{\n  "command": "ls"\n}',
      tone: "plain",
    });
    expect(line(bash(false))).toMatchObject({
      title: "Refused Bash",
      detail: "Refused by the project's policy (Bash(rm)).",
      tone: "refused",
    });
    const write = line({
      kind: "tool_decided",
      tool: "Write",
      input: { kind: "file", path: "src/a.rs", sha256: "abc" },
      allowed: false,
      by: { kind: "session_ended" },
    });
    expect([write.input, write.raw]).toEqual(["src/a.rs", "SHA-256 of what it writes: abc"]);
    expect(write.detail).toBe("Refused because the agent stopped or finished.");
    expect(
      line({
        kind: "tool_decided",
        tool: "mcp__ovra__spawn_agent",
        input: { kind: "json", text: "{}" },
        allowed: true,
        by: { kind: "role" },
      }),
    ).toMatchObject({
      title: "Allowed Ovra: spawn agent",
      detail: "Allowed by Ovra's rules for its own tools.",
      input: null,
      raw: null,
    });
    const review = line({
      kind: "tool_decided",
      tool: "mcp__ovra__request_review",
      input: { kind: "json", text: '{"summary":"Wrote NOTES.md."}' },
      allowed: true,
      by: { kind: "role" },
    });
    expect([review.title, review.input]).toEqual(["Allowed Ovra: request review", "Wrote NOTES.md."]);
    // A step the access level let through says so; a project rule is named.
    const by = (rule: string) => line({ ...bash(true), by: { kind: "policy", rule } } as AuditEvent).detail;
    expect([by("quiet mode"), by("auto Bash npm test")]).toEqual([
      "Allowed by the task's access level.",
      "Allowed by the project's policy (auto Bash npm test).",
    ]);
    // The level in force, and the person's own reason for a refusal (LAW-3).
    const refusedWith = line({
      ...bash(false),
      by: { kind: "person" },
      level: "edit_files",
      note: "Not without legal review",
    } as AuditEvent);
    expect(refusedWith.detail).toBe(
      "Refused by a person, at Access: Edit files. Their reason: “Not without legal review”",
    );
    expect(
      line({ ...bash(true), by: { kind: "policy", rule: "quiet mode" }, level: "work_alone" } as AuditEvent).detail,
    ).toBe("Allowed by the task's access level, at Access: Work alone.");
    // Cut to 4 KiB, the input may not parse: it is kept for the details only.
    const cut = line({ ...bash(true), input: { kind: "json", text: '{"command":"ls' } } as AuditEvent);
    expect([cut.input, cut.raw]).toEqual([null, '{"command":"ls']);
  });

  it("names tools for people", () => {
    expect(toolLabel("mcp__ovra__request_review")).toBe("Ovra: request review");
    expect(toolLabel("mcp__tracker__create_issue")).toBe("tracker: create issue");
    expect(toolLabel("Bash")).toBe("Bash");
    expect(toolLabel("mcp__broken")).toBe("mcp__broken");
  });

  it("warns about sessions that ran without a sandbox", () => {
    const bare = line({ kind: "session_started", mode: "direct", trusted: false, sandbox: null });
    expect(bare).toMatchObject({ tone: "warn" });
    expect(bare.detail).toBe("In the project folder, without the project's agent settings, no sandbox.");
    const boxed = line({
      kind: "session_started",
      mode: "isolated",
      trusted: true,
      sandbox: { name: "bwrap", network: "proxy", gaps: [] },
    });
    expect(boxed.detail).toBe(
      "In a separate copy of the project, with the project's agent settings, sandbox bwrap, network proxy.",
    );
    expect(boxed.tone).toBe("plain");
  });

  it("describes settings, reviews, the network and secrets", () => {
    expect(line({ kind: "trust_changed", trusted: true, fingerprint: "9f2c" })).toMatchObject({
      title: "Project settings trusted",
      detail: "Agents load the settings as they were reviewed.",
      raw: "Fingerprint of the reviewed settings: 9f2c",
    });
    expect(line({ kind: "trust_changed", trusted: false, fingerprint: null }).detail).toBe(
      "Agents no longer load them.",
    );
    const policy = line({
      kind: "policy_changed",
      policy: { rules: [{ tool: "Bash", match: "npm test", action: "auto" }] },
    });
    expect([policy.detail, policy.input]).toEqual(["Access: Ask first. 1 rule.", "auto Bash npm test"]);
    expect(line({ kind: "policy_changed", policy: { rules: [] } }).detail).toBe("Access: Ask first. No rules.");
    expect(line({ kind: "policy_changed", policy: { rules: [], quiet: true, ask_commands: true } }).detail).toBe(
      "Access: Edit files. No rules.",
    );
    // Full access as an older core stored it reads as Auto.
    expect(line({ kind: "policy_changed", policy: { rules: [], quiet: true, full_access: true } }).detail).toBe(
      "Access: Auto. No rules.",
    );
    expect(line({ kind: "policy_changed", policy: { rules: [], unsandboxed: true } }).detail).toBe(
      "Access: Ask first, also without a sandbox. No rules.",
    );
    const added = line({
      kind: "rule_added",
      rule: { tool: "Bash", match: "npm test", action: "auto", from_approval: true },
      by: { kind: "person" },
    });
    expect([added.title, added.detail]).toEqual([
      "Rule added: Bash(npm test)",
      "Always allowed from an approval, by a person.",
    ]);
    expect(line({ kind: "access_changed", from: "ask_first", level: "edit_files" }).title).toBe(
      "Access set to Edit files",
    );
    expect(line({ kind: "granted", path: "/data", write: true }).title).toBe("Allowed to change a folder");
    expect(line({ kind: "revoked", path: "/data" }).input).toBe("/data");
    expect(line({ kind: "review_decided", review: "r1", action: "partly_approved" }).title).toBe("Review partly kept");
    // A decision keeps its files and, sent back, the person's words (LAW-3).
    const asked = line({
      kind: "review_decided",
      review: "r2",
      action: "changes_asked",
      files: ["src/a.rs", "README.md"],
      more_files: 3,
      note: "Say what lint checks.",
    });
    expect([asked.title, asked.detail, asked.input]).toEqual([
      "Asked for changes",
      "Review r2, sent back with changes asked by a person. 5 files. Their words: “Say what lint checks.”",
      "src/a.rs\nREADME.md\nand 3 more",
    ]);
    expect(line({ kind: "review_decided", review: "r1", action: "approved", files: ["a.rs"] }).detail).toBe(
      "Review r1, kept by a person. 1 file.",
    );
    // The task's coordinator settled a part on the person's own words (ADR 0030).
    expect(
      line({ kind: "review_decided", review: "r3", action: "coordinator_discarded", note: "drop it" }).detail,
    ).toBe("Review r3, discarded by the coordinator on the person's words. Their words: “drop it”");
    const pushed = {
      kind: "branch_pushed",
      review: "r1",
      remote: "origin",
      branch: "ovra/t1/w",
      commit: "c9",
    } as const;
    expect(line(pushed).title).toBe("Pushed to origin/ovra/t1/w");
    const url = "https://github.com/o/r/pull/7";
    const opened = { kind: "pull_request_opened", review: "r1", remote: "origin", number: 7, url } as const;
    expect([line(opened).title, line(opened).input]).toEqual(["Pull request #7 opened", url]);
    const merged = {
      kind: "pull_request_merged",
      review: "r1",
      number: 7,
      url,
      head: "c9",
      agreed: true,
      queued: false,
    } as const;
    expect([line(merged).title, line(merged).detail]).toEqual([
      "Pull request #7 merged",
      "At c9, as the project's merge agreement lets Ovra.",
    ]);
    const queued = { ...merged, agreed: false, queued: true };
    expect([line(queued).title, line(queued).detail]).toEqual([
      "Pull request #7 set to merge when checks pass",
      "At c9, on the person's Merge.",
    ]);
    expect(line({ kind: "network_refused", host: "evil.test", reason: "not allowed" })).toMatchObject({
      title: "Network refused: evil.test",
      tone: "refused",
    });
    expect(line({ kind: "secret_used", name: "GH", host: "api.github.com" }).detail).toBe(
      "Sent to api.github.com. The log never keeps its value.",
    );
  });

  it("describes servers and loopback grants", () => {
    const by = { kind: "agent", session: "s1" } as const;
    expect(line({ kind: "server_started", server: "srv1", name: "web", generation: 2, by })).toMatchObject({
      title: "Server web started",
      detail: "Run 2, started by agent s1.",
    });
    expect(line({ kind: "server_stopped", server: "srv1", name: "web", generation: 2, code: null }).detail).toBe(
      "Run 2, ended by a signal.",
    );
    expect(line({ kind: "loopback_granted", server: "srv1", port: 5173, generation: 2 }).title).toBe(
      "Server reachable on localhost:5173",
    );
    const ran = line({ kind: "desktop_app_launched", app: "1", name: "App", command: ["dist/App", "-v"], cwd: "/w" });
    expect([ran.title, ran.input]).toEqual(["Ran App", "dist/App -v"]);
    expect(line({ kind: "desktop_app_closed", app: "1", name: "App", why: "quit" }).detail).toBe("It quit.");
    const url = "https://a.trycloudflare.com";
    expect(line({ kind: "public_link_opened", server: "srv1", name: "web", url, generation: 2 }).title).toBe(
      "Public link to web opened",
    );
    expect(line({ kind: "public_link_closed", server: "srv1", name: "web", url, why: "server" }).detail).toBe(
      `${url} closed (its server stopped).`,
    );
    const revoked = entry(4, { kind: "loopback_revoked", server: "srv1", port: 5173, generation: 2 });
    expect(shows("decisions", revoked)).toBe(false);
  });

  it("describes language servers, and warns about one without a sandbox", () => {
    const started = { kind: "language_server_started", server: "l1", name: "rust-analyzer", language: "rust" } as const;
    expect(line({ ...started, sandbox: "bubblewrap" })).toMatchObject({
      title: "Language server rust-analyzer started",
      detail: "For rust files, in the sandbox (bubblewrap).",
      tone: "plain",
    });
    expect(line({ ...started, sandbox: null }).tone).toBe("warn");
    const stopped = { kind: "language_server_stopped", server: "l1", name: "rust-analyzer", language: "rust" } as const;
    expect(line({ ...stopped, reason: null }).title).toBe("Language server rust-analyzer stopped");
    expect(line({ ...stopped, reason: "the server exited with code 2" })).toMatchObject({
      title: "Language server rust-analyzer failed",
      detail: "the server exited with code 2",
    });
  });

  it("describes browser navigations and counts refusals", () => {
    const refused = entry(5, { kind: "browser_navigation", origin: "https://x.test", allowed: false, by: "no_answer" });
    expect(describe(refused)).toMatchObject({
      title: "Browser may not open https://x.test",
      detail: "The agent's browser was refused because nobody answered in time.",
      tone: "refused",
    });
    expect(shows("refused", refused)).toBe(true);
    const allowed = line({ kind: "browser_navigation", origin: "https://x.test", allowed: true, by: "person" });
    expect(allowed.detail).toBe("The agent's browser was allowed by a person.");
    const script = line({
      kind: "browser_navigation",
      origin: "https://x.test",
      allowed: false,
      by: "person",
      script: true,
    });
    expect([script.title, script.detail]).toEqual([
      "Agent may not run scripts on https://x.test",
      "You typed there; scripts were refused by a person.",
    ]);
  });

  it("describes board entries by who wrote them", () => {
    const question = entry(6, {
      kind: "board_entry",
      task: "t1",
      entry: "b2",
      author: { kind: "worker", name: "lint" },
      what: "question",
      text: "Keep the old flag?",
    });
    expect(describe(question)).toMatchObject({
      title: "lint asked on a task board",
      detail: "Entry b2 of task t1.",
      input: "Keep the old flag?",
    });
    expect(line({ ...question.event, author: { kind: "person" }, what: "note" } as AuditEvent).title).toBe(
      "A person wrote a note on a task board",
    );
    expect([
      shows("decisions", question),
      shows("decisions", entry(7, { ...question.event, author: { kind: "person" } } as AuditEvent)),
    ]).toEqual([false, true]);
  });

  it("says why the Coordinator started a task, ending the sentence once", () => {
    const why = (reason: string) => line({ kind: "coordinator_started_task", reason }).detail;
    expect([why("the Coordinator chose a task for it"), why("the Coordinator could not answer: sign in…")]).toEqual([
      "Why: the Coordinator chose a task for it.",
      "Why: the Coordinator could not answer: sign in…",
    ]);
  });

  it("shows the check's command under Commands", () => {
    const ran = entry(9, { kind: "check_ran", command: "just check" });
    expect(describe(ran)).toMatchObject({ title: "The check ran", input: "just check", tone: "plain" });
    expect([shows("commands", ran), shows("decisions", ran)]).toEqual([true, false]);
  });

  it("shows the person's own commands as theirs, under Commands", () => {
    const ran = entry(9, { kind: "person_command", command: "pnpm test auth" });
    expect(describe(ran)).toMatchObject({
      title: "You ran a command",
      input: "pnpm test auth",
      tone: "plain",
    });
    expect([shows("commands", ran), shows("decisions", ran)]).toEqual([true, true]);
  });

  it("says when an extension's background command failed and when it turned off", () => {
    const failed = {
      kind: "extension_failed",
      ext: "acme.time",
      name: "Time",
      reason: "it exited with code 1",
    } as const;
    expect(line(failed)).toMatchObject({
      title: "Extension Time failed",
      detail: "It exited with code 1.",
      tone: "warn",
    });
    expect(line({ ...failed, turned_off: true })).toMatchObject({
      title: "Extension Time failed and is off",
      detail: "It exited with code 1. It failed five times in a row. Turn it on in Settings > Extras > Extensions.",
    });
  });

  it("filters to commands, files, the person's decisions and refusals", () => {
    const allowed = entry(1, bash(true));
    const refused = entry(2, bash(false));
    const trust = entry(3, { kind: "trust_changed", trusted: true, fingerprint: null });
    const wrote = entry(4, {
      kind: "tool_decided",
      tool: "Write",
      input: { kind: "file", path: "a.ts", sha256: null },
      allowed: true,
      by: { kind: "person" },
    });
    const all = [allowed, refused, trust, wrote];
    const kept = (filter: Parameters<typeof shows>[0]) => all.filter((e) => shows(filter, e)).map((e) => e.seq);
    expect(kept("all")).toEqual([1, 2, 3, 4]);
    expect(kept("commands")).toEqual([1, 2]);
    expect(kept("files")).toEqual([4]);
    expect(kept("decisions")).toEqual([1, 3, 4]);
    expect(kept("refused")).toEqual([2]);
  });

  it("writes local times without a locale", () => {
    expect(when(new Date(2026, 0, 2, 3, 4, 5).getTime())).toBe("2026-01-02 03:04:05");
  });
});
