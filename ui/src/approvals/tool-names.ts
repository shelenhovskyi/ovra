// Tool names as people read them. Ovra's own tools (`mcp__ovra__*`) have
// hand-written words; other MCP tools get theirs from the id: the tool's
// name in words, then its server (`mcp__redmine__get_issue` is
// "Use get issue (Redmine)"). The raw id stays in the row's tooltip.

/**
 * Ovra's tools that the part-and-board words (`describeIdeTool`) do not
 * cover, by name. Each starts with a verb that `steps.ts` turns into past
 * tense ("Read the board") and "-ing" ("Reading the board").
 */
const OVRA: Record<string, string> = {
  push: "Push the branch",
  merge: "Merge branches",
  claim: "Claim files",
  release: "Release files",
  ask: "Ask a question",
  answer: "Answer a question",
  post: "Post a note on the board",
  read_board: "Read the board",
  set_steps: "Update the task's steps",
  settle_review: "Settle agents' work on your words",
  run_long: "Start a long run",
  request_settings_change: "Ask to change a setting",
  server_list: "List the dev servers",
  server_start: "Start a dev server",
  server_stop: "Stop a dev server",
  server_restart: "Restart a dev server",
  server_logs: "Read a dev server's output",
  logs_read: "Read the task's logs",
  browser_open: "Open a page",
  browser_navigate: "Go to another page",
  browser_click: "Click on the page",
  browser_type: "Type on the page",
  browser_press_key: "Press a key on the page",
  browser_wait_for: "Wait for the page",
  browser_close: "Close a page",
  browser_snapshot: "Read the page",
  browser_console: "Read the page's console",
  browser_network: "Read the page's requests",
  browser_screenshot: "Take a screenshot",
  show_image: "Show you a picture",
  react: "React with an emoji",
  browser_inspect: "Inspect an element",
  browser_hover: "Hover over an element",
  browser_tap: "Tap on the page",
  browser_scroll: "Scroll the page",
  browser_drag: "Drag on the page",
  browser_select: "Choose an option on the page",
  browser_point: "Point at something on the page",
  browser_resize: "Resize the page",
  browser_sizes: "Take screenshots at three sizes",
  browser_metrics: "Measure the page's speed",
  browser_record: "Record the page",
  browser_diff: "Compare the page with a screenshot",
  browser_audit: "Check the page's accessibility",
  browser_route: "Answer the page's requests",
  browser_request: "Read a request in full",
  browser_har: "List the page's requests",
  browser_conditions: "Change the page's conditions",
  browser_storage: "Use the page's storage",
  browser_profile: "Profile the page",
  browser_components: "Read the page's components",
  browser_eval: "Evaluate a script in the page",
  simulator_list: "List the simulators",
  simulator_boot: "Start a simulator",
  simulator_shutdown: "Stop a simulator",
  simulator_screenshot: "Take a simulator screenshot",
  simulator_tap: "Tap on the simulator",
  simulator_swipe: "Swipe on the simulator",
  simulator_type: "Type in the simulator",
  simulator_key: "Press a key on the simulator",
  simulator_home: "Press Home on the simulator",
  simulator_install: "Install the app on the simulator",
  simulator_launch: "Start the app on the simulator",
  simulator_type_password: "Type a password in the simulator",
  simulator_logs: "Read the simulator's logs",
  simulator_crashes: "Read the simulator's crash reports",
  simulator_profile: "Profile the app in the simulator",
  simulator_ui: "Inspect the simulator's screen",
  simulator_set: "Update the simulator's settings",
  simulator_privacy: "Update an app's permissions on the simulator",
  simulator_push: "Post a push notification to the simulator",
  simulator_open_url: "Open a link on the simulator",
  term_open: "Open a terminal",
  term_send: "Type in a terminal",
  term_screen: "Read a terminal",
  term_close: "Close a terminal",
  app_reload: "Reload the app",
  app_devtools: "Find the app's DevTools link",
  db_list: "List the databases",
  db_schema: "Read a database's tables",
  db_query: "Read a database",
  db_exec: "Change a database",
  db_snapshot: "Take a database snapshot",
  db_restore: "Restore a database",
  profile_run: "Profile a command",
  tunnel_open: "Open a public link",
  tunnel_close: "Close a public link",
  desktop_launch: "Run a desktop app",
  desktop_snapshot: "Read a desktop app",
  desktop_click: "Click in a desktop app",
  desktop_type: "Type in a desktop app",
  desktop_key: "Press a key in a desktop app",
  desktop_screenshot: "Take a picture of a desktop app",
  desktop_close: "Close a desktop app",
  debug_start: "Debug a program",
  debug_break: "Place a breakpoint",
  debug_continue: "Run the program on",
  debug_stack: "Read the program's stack",
  debug_eval: "Run an expression in the program",
};

function str(input: unknown, key: string): string | undefined {
  if (typeof input !== "object" || input === null) return undefined;
  const value = (input as Record<string, unknown>)[key];
  return typeof value === "string" ? value : undefined;
}

/** A name the agent chose, pasted into a sentence only when it looks like one. */
const NAME = /^[\w.-]{1,40}$/;

/** One of Ovra's tools in words, with what the input adds when that is short and safe; null for names it does not know. */
export function ovraToolAction(name: string, input: unknown): string | null {
  const words = OVRA[name];
  if (!words) return null;
  const server = str(input, "name");
  if (name === "server_start" && server && NAME.test(server)) return `Start dev server ${server}`;
  if (name === "debug_continue" && str(input, "step") === "stop") return "Stop debugging";
  if (name === "browser_record")
    return input && (input as { on?: unknown }).on === false ? "Stop recording the page" : "Start recording the page";
  if (name === "browser_navigate") {
    const action = str(input, "action");
    if (action === "back") return "Go back";
    if (action === "forward") return "Go forward";
    if (action === "reload") return "Reload the page";
  }
  return words;
}

/** `redmine` → `Redmine`; claude.ai's connectors (`claude_ai_Gmail`) lose their prefix. */
export function serverLabel(server: string): string {
  const words = server
    .replace(/^claude_ai_/, "")
    .replace(/[_-]+/g, " ")
    .trim();
  return words.charAt(0).toUpperCase() + words.slice(1);
}

/** Another MCP server's tool in words (`Use get issue (Redmine)`), or null when `tool` is not an MCP tool id. */
export function mcpToolAction(tool: string): string | null {
  const [prefix, server, ...rest] = tool.split("__");
  const name = rest.join(" ").replace(/[_-]+/g, " ").trim();
  if (prefix !== "mcp" || !server || !name) return null;
  return `Use ${name} (${serverLabel(server)})`;
}
