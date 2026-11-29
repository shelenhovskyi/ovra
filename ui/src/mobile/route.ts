// Screens are addressed by the URL's hash, so Back on the phone works:
// `#/` Tasks, `#/task/<session>` the task that session leads (or the session
// alone, for a worker), `#/computer`.

export type Route = { screen: "home" } | { screen: "task"; session: string } | { screen: "computer" };

export function parseRoute(hash: string): Route {
  const [, screen, id] = /^#\/([a-z]+)(?:\/(.+))?$/.exec(hash) ?? [];
  let arg = "";
  try {
    arg = id ? decodeURIComponent(id) : "";
  } catch {
    return { screen: "home" };
  }
  if (screen === "task" && arg) return { screen, session: arg };
  if (screen === "computer") return { screen };
  return { screen: "home" };
}

export function href(route: Route): string {
  switch (route.screen) {
    case "home":
      return "#/";
    case "task":
      return `#/task/${encodeURIComponent(route.session)}`;
    case "computer":
      return "#/computer";
  }
}
