// Extensions' palette commands (level 3, docs/specs/extensions.md): each
// titled with its extension's name and showing its exact line. Pressing one
// runs that line, no shell, in a new terminal of the project; a refusal
// shows in the palette, where the person pressed it.

import { sentence } from "../extensions/said";
import type { ExtCommand, Project } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";
import { showTerminal } from "../terminal/open-in";
import { showList } from "./mode.svelte";
import type { Entry } from "./sources";

type Target = Pick<Workspace, "paletteOpen" | "setSide">;

/** The size a new terminal starts at; its view fits it once shown. */
const SIZE = { cols: 100, rows: 30 };

/** The commands of the extensions on in `project`; none in an untrusted one, which runs none. */
export async function extCommands(
  transport: Transport,
  workspace: Target,
  project: Project,
  group?: string,
): Promise<Entry[]> {
  if (!project.trusted) return [];
  let listed: ExtCommand[];
  try {
    listed = (await transport.call({ method: "ext.commands", params: { project: project.id } })).data;
  } catch {
    return [];
  }
  return listed.map((command) => ({
    id: `ext:${command.ext}:${command.index}`,
    label: command.title,
    line: command.line,
    group,
    run: () => run(transport, workspace, project, command),
  }));
}

async function run(transport: Transport, workspace: Target, project: Project, command: ExtCommand): Promise<void> {
  const { ext, index, line } = command;
  let why: string;
  try {
    const { data } = await transport.call({
      method: "ext.run",
      params: { project: project.id, ext, index, line, size: SIZE },
    });
    if (showTerminal(data.id, line, project.id)) {
      workspace.setSide({ open: true, tab: "terminal", scope: "project" });
      return;
    }
    // Nobody here could see or close it.
    await transport.call({ method: "terminals.close", params: { id: data.id } }).catch(() => {});
    why = "Open this project to run it in its terminal.";
  } catch (err) {
    why = sentence(err instanceof CoreError ? err.error.message : String(err));
  }
  showList({ name: command.title, placeholder: command.title, empty: why, limit: 0, entries: () => [] }, workspace);
}
