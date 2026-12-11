// Presses the person's maintenance agent asked for over the app's control
// socket (docs/specs/control-socket.md): each runs as the person's own press
// in the list would, with the same rules (a working task is not archived).

import type { ProjectId, SessionId } from "../lib/protocol";
import type { ControlMessage } from "../lib/transport";

/** What the list does for each press. */
export type ControlPresses = {
  archive(id: SessionId): Promise<void>;
  unarchive(id: SessionId): void;
  closeProject(id: ProjectId): Promise<void>;
};

export async function runControl(message: ControlMessage, presses: ControlPresses): Promise<void> {
  if ("archive" in message) await presses.archive(message.archive);
  else if ("unarchive" in message) presses.unarchive(message.unarchive);
  else if ("close_project" in message) await presses.closeProject(message.close_project);
}
