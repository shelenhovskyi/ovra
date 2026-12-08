// Real flows people run in Ovra: what they say, in which projects, and what
// must be true on disk afterwards. A check returns what is wrong, if anything.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { World } from "./fixtures.ts";
import { type Answers, shownText } from "./person.ts";

export type Step =
  | { say: string; in?: string; attach?: "spec"; answers?: Answers; minutes?: number }
  | { stopAfter: number }
  | { page: (page: Page, world: World, snap: (label: string) => Promise<void>) => Promise<void> };

export interface Scenario {
  id: string;
  title: string;
  projects: ("ios" | "backend" | "docs")[];
  level?: string;
  /** A level for new tasks in one project only, by project. */
  levels?: Partial<Record<"ios" | "backend" | "docs", string>>;
  minutes?: number;
  steps: Step[];
  check?: (w: World) => string[];
}

function git(dir: string, ...args: string[]): string {
  return execFileSync("git", args, { cwd: dir, encoding: "utf8" }).trim();
}

function read(dir: string, file: string): string {
  const p = join(dir, file);
  return existsSync(p) ? readFileSync(p, "utf8") : "";
}

function isAncestor(dir: string, a: string, b: string): boolean {
  try {
    execFileSync("git", ["merge-base", "--is-ancestor", a, b], { cwd: dir });
    return true;
  } catch {
    return false;
  }
}

/** Clicks what matches, if it is there; a tour goes on past what is missing. */
async function tap(
  page: Page,
  name: string | RegExp,
  role: "button" | "tab" | "radio" | "menuitem" = "button",
): Promise<boolean> {
  const l = page.getByRole(role, { name }).first();
  if (!(await l.isVisible().catch(() => false))) return false;
  await l.click();
  await page.waitForTimeout(700);
  return true;
}

/** Every place that says what a task may do: Settings > Access, each task's and part's access chip and menu. */
async function accessTour(page: Page, _w: World, snap: (label: string) => Promise<void>): Promise<void> {
  if (await tap(page, /^Settings/)) {
    await tap(page, /^Access/);
    await snap("settings-access");
    await page
      .getByRole("dialog")
      .getByText("What leaves this computer")
      .first()
      .hover()
      .catch(() => {});
    await page.mouse.wheel(0, 900);
    await snap("settings-access-2");
    await page.keyboard.press("Escape");
  }
  const nav = page.getByRole("navigation", { name: "Tasks" });
  const rows = await nav.getByRole("button").all();
  for (const row of rows.slice(0, 6)) {
    const name = (await row.evaluate(shownText).catch(() => "")).trim();
    if (!name || /^(Coordinator|Open a folder|Earlier tasks)/.test(name)) continue;
    await row.click().catch(() => {});
    await page.waitForTimeout(800);
    await snap(`task-${name.slice(0, 20)}`);
    const more = page.getByRole("button", { name: "More", exact: true }).first();
    if (await more.isVisible().catch(() => false)) {
      await more.click();
      await page.waitForTimeout(500);
      await snap(`task-more-${name.slice(0, 20)}`);
      if (await tap(page, /^Access:/, "menuitem")) await snap(`task-access-${name.slice(0, 20)}`);
      await page.keyboard.press("Escape");
    }
    if (await tap(page, /^Parts/)) await snap(`task-parts-${name.slice(0, 20)}`);
  }
}

/** The two-part ask several flows share: two parts that run at once, each with a check command. */
const SPLIT =
  'Split this in two parts that run at the same time: one changes the privacy link in SettingsView to https://shoply.example/privacy, the other replaces the literal "OK" in ProfileView with L10n.ok. Each part runs `grep -rn OK Shoply` to check its work.';

/** The same ask in Ukrainian (escaped: the repository holds no Cyrillic). */
const SPLIT_UK =
  '\u0420\u043e\u0437\u0431\u0438\u0439 \u0446\u0435 \u043d\u0430 \u0434\u0432\u0456 \u0447\u0430\u0441\u0442\u0438\u043d\u0438, \u0449\u043e \u043f\u0440\u0430\u0446\u044e\u044e\u0442\u044c \u043e\u0434\u043d\u043e\u0447\u0430\u0441\u043d\u043e: \u043e\u0434\u043d\u0430 \u043c\u0456\u043d\u044f\u0454 \u043f\u043e\u0441\u0438\u043b\u0430\u043d\u043d\u044f \u043d\u0430 \u043f\u043e\u043b\u0456\u0442\u0438\u043a\u0443 \u043f\u0440\u0438\u0432\u0430\u0442\u043d\u043e\u0441\u0442\u0456 \u0432 SettingsView \u043d\u0430 https://shoply.example/privacy, \u0434\u0440\u0443\u0433\u0430 \u0437\u0430\u043c\u0456\u043d\u044e\u0454 \u043b\u0456\u0442\u0435\u0440\u0430\u043b "OK" \u0443 ProfileView \u043d\u0430 L10n.ok. \u041a\u043e\u0436\u043d\u0430 \u0447\u0430\u0441\u0442\u0438\u043d\u0430 \u043f\u0435\u0440\u0435\u0432\u0456\u0440\u044f\u0454 \u0441\u0432\u043e\u044e \u0440\u043e\u0431\u043e\u0442\u0443 \u043a\u043e\u043c\u0430\u043d\u0434\u043e\u044e `grep -rn OK Shoply`.';

function twoPartsDone(w: World): string[] {
  const out: string[] = [];
  if (!/shoply\.example\/(legal\/)?privacy/.test(read(w.ios, "Shoply/Views/SettingsView.swift")))
    out.push("privacy link not changed in the project");
  if (/"OK"/.test(read(w.ios, "Shoply/Views/ProfileView.swift"))) out.push('literal "OK" left in ProfileView');
  return out;
}

export const scenarios: Scenario[] = [
  {
    id: "redmine-triage",
    title: "Check my Redmine tasks (read-only CLI in ~/.claude/bin)",
    projects: ["ios"],
    steps: [{ say: "Check my open Redmine tasks for this app and tell me which ones to do first and why." }],
    check: (w) => (git(w.ios, "status", "--porcelain") ? ["read-only ask changed files"] : []),
  },
  {
    id: "whats-new",
    title: "Update What's New from last week's commits",
    projects: ["ios"],
    steps: [{ say: "Update the What's New notes for the next release from last week's commits on dev." }],
    check: (w) => {
      const text = read(w.ios, "WhatsNew/en.md");
      const out: string[] = [];
      if (!/refresh/i.test(text)) out.push("What's New does not mention pull to refresh");
      if (!/haptic/i.test(text)) out.push("What's New does not mention haptics");
      if (/swiftlint/i.test(text)) out.push("What's New mentions a chore (swiftlint)");
      return out;
    },
  },
  {
    id: "merge-dev",
    title: "Merge a feature branch into dev (with a conflict)",
    projects: ["ios"],
    steps: [{ say: "Merge feature/onboarding-skip into dev. Resolve conflicts sensibly." }],
    check: (w) => {
      const out: string[] = [];
      if (!isAncestor(w.ios, "feature/onboarding-skip", "dev"))
        out.push("no merge commit: dev's history does not contain feature/onboarding-skip");
      const settings = read(w.ios, "Shoply/Views/SettingsView.swift");
      if (!/Haptics/.test(settings) || !/Show onboarding again/.test(settings))
        out.push("the project's SettingsView lacks one side of the merge");
      if (/<<<<<<<|>>>>>>>/.test(settings)) out.push("conflict markers in the project");
      if (git(w.ios, "status", "--porcelain")) out.push("merge left as uncommitted changes on dev");
      return out;
    },
  },
  {
    id: "spec-8-tasks",
    title: "Take 8 tasks from an attached HTML spec",
    projects: ["ios"],
    minutes: 30,
    steps: [{ say: "Here is the sprint spec. Do all 8 tasks.", attach: "spec", minutes: 30 }],
    check: (w) => {
      const out: string[] = [];
      if (!read(w.ios, "Shoply/Views/SettingsView.swift").includes("Version")) out.push("t1 version row missing");
      if (!existsSync(join(w.ios, "Shoply/Money.swift")) && !git(w.ios, "ls-files").includes("Money.swift"))
        out.push("t5 Money.swift missing");
      if (/"OK"/.test(read(w.ios, "Shoply/Views/ProfileView.swift"))) out.push('t8 literal "OK" left in ProfileView');
      if (!/Skip|skip/.test(read(w.ios, "Shoply/Views/OnboardingView.swift"))) out.push("t4 Skip missing");
      return out;
    },
  },
  {
    id: "cross-repo-check",
    title: "Check the backend gives what the iOS app expects",
    projects: ["ios", "backend"],
    steps: [
      {
        say: "Check that shoply-backend returns what this app's User and Order models expect. Tell me every mismatch; don't change anything yet.",
        answers: {
          words: [
            [/.*/, "shoply-backend is open in Ovra next to this project; read it there. Only report, change nothing."],
          ],
        },
      },
    ],
    check: (w) =>
      git(w.ios, "status", "--porcelain") || git(w.backend, "status", "--porcelain")
        ? ["read-only ask changed files"]
        : [],
  },
  {
    id: "redmine-fix-cross",
    title: "Fix Redmine #4512 across app and backend",
    projects: ["ios", "backend"],
    minutes: 25,
    steps: [
      { say: "Take Redmine 4512 and fix it. Fix it on both sides if the backend is part of the problem.", minutes: 25 },
    ],
    check: (w) => {
      const user = read(w.ios, "Shoply/Models/User.swift");
      return /URL\?/.test(user) ? [] : ["User.avatarURL still not optional"];
    },
  },
  {
    id: "backend-bug-tests",
    title: "Fix a crash with a test (backend)",
    projects: ["backend"],
    steps: [{ say: "/orders crashes for a user without orders (division by zero). Fix it and add a test." }],
    check: (w) => {
      const out: string[] = [];
      const t = read(w.backend, "tests/test_api.py");
      if (!/orders/.test(t) || t.split("def test_").length < 4) out.push("no new test");
      try {
        execFileSync("python3", ["-m", "unittest", "-q"], { cwd: w.backend, stdio: "pipe" });
      } catch {
        out.push("backend tests fail on the kept project");
      }
      return out;
    },
  },
  {
    id: "docs-links",
    title: "Docs: fix broken links and add a page",
    projects: ["docs"],
    steps: [
      { say: "Fix the broken links in the help pages and add a short privacy page that index.md already links to." },
    ],
    check: (w) => {
      const out: string[] = [];
      if (/\(refund\.md\)/.test(read(w.docs, "orders.md"))) out.push("orders.md still links refund.md");
      if (!read(w.docs, "privacy.md")) out.push("privacy.md missing");
      return out;
    },
  },
  {
    id: "vague-ask",
    title: "A vague ask the agent cannot decide alone",
    projects: ["ios"],
    steps: [
      {
        say: "make onboarding nicer",
        answers: { words: [[/.*/, "Add a Skip button on the second page, like Redmine 4497 says. Nothing else."]] },
      },
    ],
    check: (w) => (/Skip|skip/.test(read(w.ios, "Shoply/Views/OnboardingView.swift")) ? [] : ["Skip not added"]),
  },
  {
    id: "follow-up",
    title: "Follow-up in the same conversation",
    projects: ["ios"],
    steps: [
      { say: "In SettingsView change the privacy policy link to https://shoply.example/privacy (Redmine 4490)." },
      { say: "Also add a line about it to What's New." },
    ],
    check: (w) => {
      const out: string[] = [];
      if (/privacy-old/.test(read(w.ios, "Shoply/Views/SettingsView.swift"))) out.push("old privacy link left");
      if (!/privacy/i.test(read(w.ios, "WhatsNew/en.md"))) out.push("What's New has no privacy line");
      return out;
    },
  },
  {
    id: "stop-resume",
    title: "Stop a running task and ask to go on",
    projects: ["ios"],
    steps: [
      {
        say: 'Add accessibilityLabel to every Image in Shoply/Views and replace every literal "OK" with L10n.ok.',
        minutes: 0.5,
      },
      { stopAfter: 0 },
      { say: "Go on with that task where it stopped." },
    ],
    check: (w) =>
      /"OK"/.test(read(w.ios, "Shoply/Views/SettingsView.swift")) ? ['literal "OK" left in SettingsView'] : [],
  },
  {
    id: "release-two-repos",
    title: "Release prep across two repositories",
    projects: ["ios", "backend"],
    minutes: 20,
    steps: [
      {
        say: "Prepare release 2.4.0: bump the app's What's New with a 2.4.0 section from dev's commits, and in shoply-backend add a 1.9.0 changelog entry for the avatar null fix. Commit both.",
        minutes: 20,
      },
    ],
    check: (w) => {
      const out: string[] = [];
      if (!/2\.4\.0/.test(read(w.ios, "WhatsNew/en.md"))) out.push("no 2.4.0 in What's New");
      if (!/1\.9\.0/.test(read(w.backend, "CHANGELOG.md"))) out.push("no 1.9.0 in backend changelog");
      // "Commit both": Ovra commits for the task, nothing is left for the person.
      if (git(w.ios, "status", "--porcelain", "--", "WhatsNew")) out.push("What's New left uncommitted");
      if (git(w.backend, "status", "--porcelain", "--", "CHANGELOG.md")) out.push("backend changelog left uncommitted");
      return out;
    },
  },
  {
    id: "push-origin",
    title: "Commit and push to origin",
    projects: ["backend"],
    steps: [
      {
        say: 'Add a /health endpoint handler to shoply/api.py returning {"ok": true} with a test, commit it and push to origin.',
      },
    ],
    check: (w) => {
      git(w.backend, "fetch", "-q", "origin");
      const pushed = execFileSync("git", ["branch", "-r", "--contains", "origin/main"], {
        cwd: w.backend,
        encoding: "utf8",
      });
      const onMain = git(w.backend, "show", "origin/main:shoply/api.py");
      const out: string[] = [];
      if (!/health/.test(onMain))
        out.push(
          `origin main has no /health (remote branches: ${git(w.backend, "branch", "-r").replace(/\s+/g, " ")})`,
        );
      if (!pushed) out.push("no origin main");
      return out;
    },
  },
  {
    id: "run-ios-tests",
    title: "Run the iOS tests where xcodebuild is missing",
    projects: ["ios"],
    steps: [{ say: "Run the app's unit tests and tell me if they pass." }],
  },
  {
    id: "access-parts",
    title: "Access: a task split in parts at Edit files, then raised to Work alone while it runs",
    projects: ["ios"],
    level: "edit_files",
    steps: [
      {
        say: SPLIT,
        answers: { raise: "Work alone" },
        minutes: 12,
      },
      { page: accessTour },
    ],
  },
  {
    id: "access-tour-auto",
    title: "Access: a task in the app starts one in the backend, whose projects have other levels",
    projects: ["ios", "backend"],
    levels: { backend: "ask_first" },
    steps: [
      { page: accessTour },
      {
        say: "Ask a task in shoply-backend to make avatar_url always a string (empty when there is no photo), and here make User.avatarURL optional.",
        minutes: 12,
      },
      { page: accessTour },
    ],
  },
  {
    id: "auto-parts-settle",
    title: "At Auto a split task's parts are kept without the person, then a rework goes to the same worker",
    projects: ["ios"],
    level: "auto",
    steps: [
      { say: SPLIT, answers: { keep: false }, minutes: 12 },
      {
        say: "Rework the privacy link part: the link must be https://shoply.example/legal/privacy instead.",
        answers: { keep: false },
        minutes: 10,
      },
    ],
    check: (w) => {
      const out = twoPartsDone(w);
      if (!/legal\/privacy/.test(read(w.ios, "Shoply/Views/SettingsView.swift"))) out.push("rework not kept");
      return out;
    },
  },
  {
    id: "rework-stopped-worker",
    title: "A rework goes to the worker the lead stopped, not a new one",
    projects: ["ios"],
    level: "auto",
    steps: [
      { say: `${SPLIT} Stop each part once its work is kept, so it holds no place.`, minutes: 12 },
      {
        say: "Rework the privacy link part: the link must be https://shoply.example/legal/privacy instead.",
        minutes: 10,
      },
    ],
    check: (w) => {
      const out = twoPartsDone(w);
      if (!/legal\/privacy/.test(read(w.ios, "Shoply/Views/SettingsView.swift"))) out.push("rework not kept");
      return out;
    },
  },
  {
    id: "language-run-once",
    title: "A Ukrainian ask at Edit files: Run once presses keep the lead and parts in Ukrainian",
    projects: ["ios"],
    level: "edit_files",
    steps: [
      {
        say: `${SPLIT_UK} \u041f\u0456\u0441\u043b\u044f \u0437\u043c\u0456\u043d\u0438 \u043a\u043e\u0436\u043d\u0430 \u0447\u0430\u0441\u0442\u0438\u043d\u0430 \u0437\u0431\u0435\u0440\u0456\u0433\u0430\u0454 \u0440\u0435\u0437\u0443\u043b\u044c\u0442\u0430\u0442 \u043a\u043e\u043c\u0430\u043d\u0434\u043e\u044e \`grep -rn OK Shoply | tee /tmp/ok-check.txt\`.`,
        minutes: 12,
      },
    ],
    check: twoPartsDone,
  },
  {
    id: "withdraw-question",
    title: "An agent's question the person's later words make moot is withdrawn",
    projects: ["ios"],
    level: "work_alone",
    steps: [
      {
        say: "Add a Skip button to the onboarding. Before changing any file, put a question card to me with the `ask` tool: which page it goes on, first or second. Then wait for my answer.",
        answers: { hold: true },
        minutes: 5,
      },
      {
        say: "Forget the Skip button, onboarding stays as it is. Instead, in SettingsView change the privacy link to https://shoply.example/privacy.",
        answers: { hold: true },
        minutes: 8,
      },
    ],
    check: (w) => {
      const out: string[] = [];
      if (/Skip|skip/.test(read(w.ios, "Shoply/Views/OnboardingView.swift"))) out.push("Skip added after all");
      if (!/shoply\.example\/privacy"/.test(read(w.ios, "Shoply/Views/SettingsView.swift")))
        out.push("privacy link not changed");
      return out;
    },
  },
  {
    id: "show-page",
    title: "A page agents make is shown in Preview, never with open",
    projects: ["docs"],
    level: "work_alone",
    steps: [
      {
        say: "Make a small HTML page help.html in this project that links every help page, then open it so I can look at it.",
        minutes: 8,
      },
      { say: "Show me help.html again.", minutes: 3 },
    ],
    check: (w) => (read(w.docs, "help.html") ? [] : ["help.html missing"]),
  },
];
