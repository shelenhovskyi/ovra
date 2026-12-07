// Sample projects for the real-flow runs: an iOS-like app, the backend it
// talks to, a docs site, a read-only Redmine-like CLI in ~/.claude/bin and a
// local "origin" each project can push to. Every run makes them afresh.
import { execFileSync } from "node:child_process";
import { chmodSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

export interface World {
  base: string;
  home: string;
  ios: string;
  backend: string;
  docs: string;
  spec: string;
}

function put(root: string, files: Record<string, string>): void {
  for (const [path, text] of Object.entries(files)) {
    const file = join(root, path);
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, text);
  }
}

function git(dir: string, home: string, args: string[], date?: string): string {
  const env: NodeJS.ProcessEnv = { PATH: process.env.PATH, HOME: home, LANG: "C.UTF-8" };
  if (date) {
    env.GIT_AUTHOR_DATE = date;
    env.GIT_COMMITTER_DATE = date;
  }
  return execFileSync("git", args, { cwd: dir, env, encoding: "utf8" });
}

/** An ISO date `days` before now, at a working hour. */
function daysAgo(days: number, hour = 11): string {
  const d = new Date(Date.now() - days * 86_400_000);
  d.setUTCHours(hour, 17, 0, 0);
  return d.toISOString();
}

function commit(dir: string, home: string, files: Record<string, string>, message: string, days: number): void {
  put(dir, files);
  git(dir, home, ["add", "-A"]);
  git(dir, home, ["commit", "-q", "-m", message], daysAgo(days));
}

/** A bare repository beside `dir`, set as its `origin`, with `branches` pushed. */
function origin(dir: string, home: string, branches: string[]): void {
  const bare = `${dir}.origin.git`;
  execFileSync("git", ["init", "-q", "--bare", bare]);
  git(dir, home, ["remote", "add", "origin", bare]);
  for (const b of branches) git(dir, home, ["push", "-q", "origin", b]);
}

const REDMINE = `#!/bin/sh
# Read-only Redmine client (sample data for Ovra's real-flow runs).
case "$1" in
  issues)
    cat <<'EOF'
#     Tracker  Status       Priority  Assignee  Subject
4512  Bug      New          Urgent    me        Profile screen crashes when the avatar URL is missing
4508  Bug      In progress  High      me        Orders list shows the wrong total after a refund
4497  Feature  New          Normal    me        Onboarding: add a "Skip" button on the second page
4490  Task     Feedback     Low       me        Update the privacy policy link in Settings
4471  Bug      New          High      anna      Push notifications arrive twice on iPad
EOF
    ;;
  show)
    case "$2" in
      4512) cat <<'EOF'
#4512 Bug, Urgent, New, assigned to me
Profile screen crashes when the avatar URL is missing

Steps: sign in as a user without a photo, open Profile. The app crashes.
Backend sends {"id": 7, "name": "Ira", "avatar_url": null}.
Expected: a placeholder avatar, no crash.
EOF
      ;;
      4508) cat <<'EOF'
#4508 Bug, High, In progress, assigned to me
Orders list shows the wrong total after a refund

After a partial refund the list still shows the full amount. The backend
returns "refunded" in cents on /orders; the app ignores it.
EOF
      ;;
      4497) cat <<'EOF'
#4497 Feature, Normal, New, assigned to me
Onboarding: add a "Skip" button on the second page

Design: text button "Skip", top right, goes straight to the home screen and
marks onboarding as seen.
EOF
      ;;
      4490) cat <<'EOF'
#4490 Task, Low, Feedback, assigned to me
Update the privacy policy link in Settings

The privacy policy moved to https://shoply.example/privacy (was /privacy-old).
EOF
      ;;
      4471) cat <<'EOF'
#4471 Bug, High, New, assigned to anna
Push notifications arrive twice on iPad

iPad only, since 2.3.0. Probably the token is registered twice.
EOF
      ;;
      *) echo "redmine: issue $2 not found" >&2; exit 1 ;;
    esac
    ;;
  *)
    echo "usage: redmine issues | redmine show <id>   (read-only)" >&2
    exit 2
    ;;
esac
`;

const SPEC = `<!doctype html>
<html><head><meta charset="utf-8"><title>Sprint 48 - iOS</title></head>
<body>
<h1>Sprint 48: iOS app</h1>
<p>Eight small tasks for the iOS app. Each is independent. Keep the code style.</p>
<ol>
<li id="t1"><b>Settings: app version row.</b> Show "Version X (build Y)" at the bottom of SettingsView, from the bundle values.</li>
<li id="t2"><b>Profile: placeholder avatar.</b> When avatarURL is nil show the initials of the name in a circle.</li>
<li id="t3"><b>Orders: show refunds.</b> Order has a refunded amount in cents; OrdersView shows "Refunded 12.50" under the total when it is above 0.</li>
<li id="t4"><b>Onboarding: Skip button.</b> Second page gets a "Skip" button that marks onboarding as seen.</li>
<li id="t5"><b>Formatting: one money formatter.</b> Move the three copies of the cents-to-string code into Money.swift and use it everywhere.</li>
<li id="t6"><b>Tests: Money formatter.</b> Unit tests for Money.format: 0, 1, 1050, 123456 cents.</li>
<li id="t7"><b>Accessibility: labels.</b> Every Image in Views/ gets an accessibilityLabel.</li>
<li id="t8"><b>Strings: no hard-coded "OK".</b> Use L10n.ok everywhere instead of the literal "OK".</li>
</ol>
</body></html>
`;

function makeIos(dir: string, home: string): void {
  mkdirSync(dir, { recursive: true });
  git(dir, home, ["init", "-q", "-b", "main"]);
  commit(
    dir,
    home,
    {
      "README.md": "# Shoply iOS\n\nThe Shoply shopping app for iPhone and iPad (SwiftUI).\n",
      "CLAUDE.md":
        "# Shoply iOS\n\n- SwiftUI app, sources in `Shoply/`, tests in `ShoplyTests/`.\n- Branches: `main` is released, `dev` is the next release; features go into `dev`.\n- Tasks live in Redmine. Use the read-only CLI `~/.claude/bin/redmine` (`redmine issues`, `redmine show <id>`).\n- The backend is the sibling project `shoply-backend`.\n- What's New notes for the App Store are in `WhatsNew/en.md`, newest release on top, plain words for customers.\n",
      ".gitignore": "build/\nDerivedData/\n*.xcuserstate\n",
      "Shoply.xcodeproj/project.pbxproj":
        "// !$*UTF8*$!\n{ archiveVersion = 1; objectVersion = 56; rootObject = 0; }\n",
      "Shoply/ShoplyApp.swift":
        "import SwiftUI\n\n@main\nstruct ShoplyApp: App {\n    var body: some Scene {\n        WindowGroup { RootView() }\n    }\n}\n",
      "Shoply/Models/User.swift":
        'struct User: Codable {\n    let id: Int\n    let name: String\n    let avatarURL: URL\n\n    enum CodingKeys: String, CodingKey {\n        case id, name\n        case avatarURL = "avatarUrl"\n    }\n}\n',
      "Shoply/Models/Order.swift":
        'struct Order: Codable, Identifiable {\n    let id: Int\n    let totalCents: Int\n\n    var totalText: String {\n        String(format: "%.2f", Double(totalCents) / 100)\n    }\n}\n',
      "Shoply/Views/ProfileView.swift":
        'import SwiftUI\n\nstruct ProfileView: View {\n    let user: User\n\n    var body: some View {\n        VStack {\n            AsyncImage(url: user.avatarURL)\n                .frame(width: 96, height: 96)\n            Text(user.name).font(.title)\n            Button("OK") {}\n        }\n    }\n}\n',
      "Shoply/Views/OrdersView.swift":
        'import SwiftUI\n\nstruct OrdersView: View {\n    let orders: [Order]\n\n    var body: some View {\n        List(orders) { order in\n            HStack {\n                Image(systemName: "bag")\n                Text("#\\(order.id)")\n                Spacer()\n                Text(String(format: "%.2f", Double(order.totalCents) / 100))\n            }\n        }\n    }\n}\n',
      "Shoply/Views/SettingsView.swift":
        'import SwiftUI\n\nstruct SettingsView: View {\n    var body: some View {\n        Form {\n            Link("Privacy policy", destination: URL(string: "https://shoply.example/privacy-old")!)\n            Button("OK") {}\n        }\n    }\n}\n',
      "Shoply/Views/RootView.swift":
        'import SwiftUI\n\nstruct RootView: View {\n    @AppStorage("onboardingSeen") var seen = false\n\n    var body: some View {\n        if seen { TabView { OrdersView(orders: []); SettingsView() } } else { OnboardingView() }\n    }\n}\n',
      "Shoply/Views/OnboardingView.swift":
        'import SwiftUI\n\nstruct OnboardingView: View {\n    @AppStorage("onboardingSeen") var seen = false\n    @State private var page = 0\n\n    var body: some View {\n        TabView(selection: $page) {\n            Text("Welcome to Shoply").tag(0)\n            Text("Track every order").tag(1)\n            Button("Start") { seen = true }.tag(2)\n        }\n    }\n}\n',
      "Shoply/L10n.swift": 'enum L10n {\n    static let ok = "OK"\n}\n',
      "ShoplyTests/OrderTests.swift":
        'import XCTest\n@testable import Shoply\n\nfinal class OrderTests: XCTestCase {\n    func testTotalText() {\n        XCTAssertEqual(Order(id: 1, totalCents: 1050).totalText, "10.50")\n    }\n}\n',
      "WhatsNew/en.md":
        "# What's New\n\n## 2.3.0\n\n- Faster checkout.\n- You can now save items for later.\n\n## 2.2.0\n\n- Dark mode.\n",
    },
    "Shoply 2.3.0",
    30,
  );
  git(dir, home, ["tag", "v2.3.0"]);
  git(dir, home, ["checkout", "-q", "-b", "dev"]);
  commit(
    dir,
    home,
    {
      "Shoply/Views/OrdersView.swift":
        'import SwiftUI\n\nstruct OrdersView: View {\n    let orders: [Order]\n\n    var body: some View {\n        List(orders) { order in\n            HStack {\n                Image(systemName: "bag")\n                Text("#\\(order.id)")\n                Spacer()\n                Text(order.totalText)\n            }\n        }\n        .refreshable {}\n    }\n}\n',
    },
    "Orders: pull to refresh",
    6,
  );
  commit(
    dir,
    home,
    {
      "Shoply/Views/SettingsView.swift":
        'import SwiftUI\n\nstruct SettingsView: View {\n    @AppStorage("haptics") var haptics = true\n\n    var body: some View {\n        Form {\n            Toggle("Haptics", isOn: $haptics)\n            Link("Privacy policy", destination: URL(string: "https://shoply.example/privacy-old")!)\n            Button("OK") {}\n        }\n    }\n}\n',
    },
    "Settings: haptics switch (SHOP-4460)",
    5,
  );
  commit(
    dir,
    home,
    {
      "Shoply/Models/Order.swift":
        'struct Order: Codable, Identifiable {\n    let id: Int\n    let totalCents: Int\n\n    var totalText: String {\n        String(format: "%.2f", Double(totalCents) / 100)\n    }\n\n    var isEmpty: Bool { totalCents == 0 }\n}\n',
    },
    "fix: crash on orders with zero total (#4466)",
    4,
  );
  commit(dir, home, { ".swiftlint.yml": "line_length: 140\n" }, "chore: swiftlint line length", 3);
  // A feature branch from dev that conflicts with dev on SettingsView.
  git(dir, home, ["checkout", "-q", "-b", "feature/onboarding-skip", "HEAD~3"]);
  commit(
    dir,
    home,
    {
      "Shoply/Views/OnboardingView.swift":
        'import SwiftUI\n\nstruct OnboardingView: View {\n    @AppStorage("onboardingSeen") var seen = false\n    @State private var page = 0\n\n    var body: some View {\n        TabView(selection: $page) {\n            Text("Welcome to Shoply").tag(0)\n            Text("Track every order").tag(1)\n            Button("Start") { seen = true }.tag(2)\n        }\n        .overlay(alignment: .topTrailing) {\n            if page == 1 { Button("Skip") { seen = true } }\n        }\n    }\n}\n',
    },
    "Onboarding: Skip button (#4497)",
    2,
  );
  commit(
    dir,
    home,
    {
      "Shoply/Views/SettingsView.swift":
        'import SwiftUI\n\nstruct SettingsView: View {\n    var body: some View {\n        Form {\n            Button("Show onboarding again") { UserDefaults.standard.set(false, forKey: "onboardingSeen") }\n            Link("Privacy policy", destination: URL(string: "https://shoply.example/privacy-old")!)\n            Button("OK") {}\n        }\n    }\n}\n',
    },
    "Settings: show onboarding again",
    1,
  );
  git(dir, home, ["checkout", "-q", "dev"]);
  origin(dir, home, ["main", "dev", "feature/onboarding-skip"]);
}

function makeBackend(dir: string, home: string): void {
  mkdirSync(dir, { recursive: true });
  git(dir, home, ["init", "-q", "-b", "main"]);
  commit(
    dir,
    home,
    {
      "README.md":
        "# Shoply backend\n\nThe API the Shoply apps use. Python, standard library only.\n\nRun the tests: `python3 -m unittest`\n",
      ".gitignore": "__pycache__/\n",
      "shoply/__init__.py": "",
      "shoply/api.py":
        '"""Shoply API handlers: each takes the store and returns a JSON-ready dict."""\n\n\ndef user(store, user_id):\n    u = store["users"][user_id]\n    return {"id": u["id"], "name": u["name"], "avatar_url": u.get("photo")}\n\n\ndef orders(store, user_id):\n    items = [o for o in store["orders"] if o["user"] == user_id]\n    total = sum(o["total"] for o in items)\n    return {\n        "orders": [{"id": o["id"], "totalCents": o["total"], "refunded": o.get("refunded", 0)} for o in items],\n        "average": total / len(items),\n    }\n',
      "tests/__init__.py": "",
      "tests/test_api.py":
        'import unittest\n\nfrom shoply import api\n\nSTORE = {\n    "users": {7: {"id": 7, "name": "Ira", "photo": None}},\n    "orders": [{"id": 1, "user": 7, "total": 1050}],\n}\n\n\nclass ApiTest(unittest.TestCase):\n    def test_user(self):\n        self.assertEqual(api.user(STORE, 7)["name"], "Ira")\n\n    def test_orders(self):\n        self.assertEqual(api.orders(STORE, 7)["average"], 1050)\n\n\nif __name__ == "__main__":\n    unittest.main()\n',
      "CHANGELOG.md": "# Changelog\n\n## 1.8.0\n\n- Refunds on /orders.\n",
    },
    "backend 1.8.0",
    20,
  );
  origin(dir, home, ["main"]);
}

function makeDocs(dir: string, home: string): void {
  mkdirSync(dir, { recursive: true });
  git(dir, home, ["init", "-q", "-b", "main"]);
  commit(
    dir,
    home,
    {
      "README.md": "# Shoply docs\n\nCustomer help pages, Markdown. `index.md` lists every page.\n",
      "index.md":
        "# Shoply help\n\n- [Orders](orders.md)\n- [Refunds](refunds.md)\n- [Your profile](profile.md)\n- [Privacy](privacy.md)\n",
      "orders.md":
        "# Orders\n\nSee all your orders in the Orders tab. Pull down to refresh. See [refunds](refund.md).\n",
      "refunds.md": "# Refunds\n\nRefunds take 3-5 days. Contact [support](support.md).\n",
      "profile.md": "# Your profile\n\nChange your photo in Profile.\n",
    },
    "docs: first pages",
    15,
  );
}

/** Makes every sample project and the person's home under `base`. */
export function makeWorld(base: string): World {
  const home = join(base, "home");
  mkdirSync(join(home, ".claude", "bin"), { recursive: true });
  writeFileSync(join(home, ".claude", "settings.json"), "{}\n");
  writeFileSync(
    join(home, ".gitconfig"),
    "[user]\n\tname = Ira Walker\n\temail = ira@example.invalid\n[init]\n\tdefaultBranch = main\n",
  );
  const redmine = join(home, ".claude", "bin", "redmine");
  writeFileSync(redmine, REDMINE);
  chmodSync(redmine, 0o755);
  const projects = join(base, "Projects");
  const world: World = {
    base,
    home,
    ios: join(projects, "shoply-ios"),
    backend: join(projects, "shoply-backend"),
    docs: join(projects, "shoply-docs"),
    spec: join(base, "Downloads", "sprint-48.html"),
  };
  makeIos(world.ios, home);
  makeBackend(world.backend, home);
  makeDocs(world.docs, home);
  put(dirname(world.spec), { "sprint-48.html": SPEC });
  return world;
}
