// Screens are addressed by the URL's hash, so Back on the phone works:
// `#/` Tasks, `#/task/<session>` the task that session leads (or the session
// alone, for a worker), `#/coordinator/<project>` a project's Coordinator
// (`#/coordinator` for the first project), `#/computer`.

export type Route =
  | { screen: "home" }
  | { screen: "task"; session: string }
  | { screen: "coordinator"; project?: string }
  | { screen: "computer" };

export function parseRoute(hash: string): Route {
  const [, screen, id] = /^#\/([a-z]+)(?:\/(.+))?$/.exec(hash) ?? [];
  let arg = "";
  try {
    arg = id ? decodeURIComponent(id) : "";
  } catch {
    return { screen: "home" };
  }
  if (screen === "task" && arg) return { screen, session: arg };
  if (screen === "coordinator") return arg ? { screen, project: arg } : { screen };
  if (screen === "computer") return { screen };
  return { screen: "home" };
}

export function href(route: Route): string {
  switch (route.screen) {
    case "home":
      return "#/";
    case "task":
      return `#/task/${encodeURIComponent(route.session)}`;
    case "coordinator":
      return route.project ? `#/coordinator/${encodeURIComponent(route.project)}` : "#/coordinator";
    case "computer":
      return "#/computer";
  }
}
