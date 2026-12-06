// Screens are addressed by the URL's hash, so Back on the phone works:
// `#/` Needs you, `#/tasks` every task by project, `#/task/<session>` the
// task that session leads (or the session alone, for a worker),
// `#/ask/<request>` one request in full, `#/review/<session>` what a task
// did, ready to keep, `#/coordinator/<project>` a project's Coordinator
// (`#/coordinator` for the first project), `#/computer`.

export type Route =
  | { screen: "home" }
  | { screen: "tasks" }
  | { screen: "task"; session: string }
  | { screen: "ask"; request: string }
  | { screen: "review"; session: string }
  | { screen: "coordinator"; project?: string }
  | { screen: "computer" };

/** The tab a screen belongs to: Back from it goes there. */
export type Tab = "home" | "tasks" | "coordinator" | "computer";

export function parseRoute(hash: string): Route {
  const [, screen, id] = /^#\/([a-z]+)(?:\/(.+))?$/.exec(hash) ?? [];
  let arg = "";
  try {
    arg = id ? decodeURIComponent(id) : "";
  } catch {
    return { screen: "home" };
  }
  if (screen === "task" && arg) return { screen, session: arg };
  if (screen === "ask" && arg) return { screen, request: arg };
  if (screen === "review" && arg) return { screen, session: arg };
  if (screen === "coordinator") return arg ? { screen, project: arg } : { screen };
  if (screen === "computer" || screen === "tasks") return { screen };
  return { screen: "home" };
}

export function href(route: Route): string {
  switch (route.screen) {
    case "home":
      return "#/";
    case "tasks":
      return "#/tasks";
    case "task":
      return `#/task/${encodeURIComponent(route.session)}`;
    case "ask":
      return `#/ask/${encodeURIComponent(route.request)}`;
    case "review":
      return `#/review/${encodeURIComponent(route.session)}`;
    case "coordinator":
      return route.project ? `#/coordinator/${encodeURIComponent(route.project)}` : "#/coordinator";
    case "computer":
      return "#/computer";
  }
}

/** The tab bar shows on a tab's own screen; a screen opened from one has Back instead. */
export function tabOf(route: Route): Tab | null {
  switch (route.screen) {
    case "home":
    case "tasks":
    case "coordinator":
    case "computer":
      return route.screen;
    default:
      return null;
  }
}
