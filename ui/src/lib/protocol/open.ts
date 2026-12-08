import type { ProjectId } from "./projects";

export type OpenRequest =
  | {
      method: "open.external";
      params: { project: ProjectId; path: string; line: number | null };
    }
  | {
      /** Opens a web page in the system browser; only http and https URLs. */
      method: "open.url";
      params: { url: string };
    }
  | {
      /** Shows a file or folder in the system file manager; `""` is the project folder. */
      method: "open.reveal";
      params: { project: ProjectId; path: string };
    }
  | {
      /** Opens a file in the system's default app for its type; a file that could run as a program is refused. */
      method: "open.default";
      params: { project: ProjectId; path: string };
    }
  | {
      /** Shows a file outside every project (absolute path) in the file manager; only where `fs.read_outside` reads one. */
      method: "open.reveal_outside";
      params: { path: string };
    }
  | {
      /** Opens a file outside every project in the default app, as `open.default`; only where `fs.read_outside` reads one. */
      method: "open.default_outside";
      params: { path: string };
    }
  | {
      /** Opens a file in the app the person picked (`app`: the full path of a macOS app); macOS only. */
      method: "open.with";
      params: { project: ProjectId; path: string; app: string };
    };
