// Where a link in what an agent said goes when the person clicks it.

import { resolveLink } from "../viewers/links";

export type ChatLink =
  | { kind: "web"; url: string }
  | { kind: "file"; path: string; line: number | null }
  /** A file outside the project, by its absolute path: an agent's note or draft in a temporary folder, read through `fs.read_outside`. */
  | { kind: "outside"; path: string; line: number | null }
  | null;

/**
 * `projectRoot` and `sessionRoot` are absolute folders. Web pages open in the
 * system browser; a file opens in the editor only when the session works in
 * the project's own checkout, since a worktree's copy is not the file the
 * editor would show. A line suffix (`:12`, `:12:3`, `#L12`) names the line.
 * Any other absolute path (or `file://` link) is a file outside the project.
 */
export function chatLink(href: string, projectRoot: string | null, sessionRoot: string | null): ChatLink {
  if (/^https?:\/\//i.test(href)) {
    const link = resolveLink("", href);
    return link.kind === "web" ? link : null;
  }
  let target: string;
  try {
    target = decodeURIComponent(href.replace(/^file:\/\/(?=\/)/i, ""));
  } catch {
    return null;
  }
  const spot = /(?::(\d+)(?::\d+)?|#L(\d+))$/.exec(target);
  const line = spot ? Number(spot[1] ?? spot[2]) : null;
  if (spot) target = target.slice(0, spot.index);
  // A query or an anchor in the file is not part of its name.
  target = target.split(/[?#]/)[0] ?? "";
  if (target === "") return null;
  // Other schemes (javascript:, file:, C:) and host-relative links go nowhere.
  if (/^[a-z][a-z0-9+.-]*:|^\/\/|\\/i.test(target)) return null;
  const inside = projectRoot !== null && sessionRoot === projectRoot;
  if (target.startsWith("/")) {
    if (!inside || !target.startsWith(`${projectRoot}/`)) return { kind: "outside", path: target, line };
    target = target.slice(projectRoot.length + 1);
  }
  if (!inside) return null;
  // resolveLink decodes again and stops at ? and #: hand it the path encoded.
  const link = resolveLink("", target.split("/").map(encodeURIComponent).join("/"));
  return link.kind === "file" ? { ...link, line } : null;
}

/** Whether absolute `path` lies in a temporary folder, the only place outside a project Ovra opens a file from (`fs.read_outside`). */
export function inTemp(path: string): boolean {
  return /^\/(?:private\/)?(?:tmp\/|var\/folders\/\w+\/\w+\/T\/)./.test(path);
}

/** A project path as a link in the conversation: each part encoded, so a `%`, `#` or `?` in a name stays the name's. */
export function linkTo(path: string): string {
  return path.split("/").map(encodeURIComponent).join("/");
}
