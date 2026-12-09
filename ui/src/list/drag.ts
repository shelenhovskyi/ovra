// Dragging projects in the list (docs/specs/project-groups.md): what is
// dragged travels as its id under Ovra's own type, so a file or text dragged
// in from elsewhere is never taken for a project.

import type { ProjectId } from "../lib/protocol";

const TYPE = "application/x-ovra-project";

/** Starts dragging `id`. */
export function dragProject(event: DragEvent, id: ProjectId): void {
  if (!event.dataTransfer) return;
  event.dataTransfer.setData(TYPE, id);
  event.dataTransfer.effectAllowed = "move";
}

/** Whether a project is being dragged over: the drop may land here. */
export function carriesProject(event: DragEvent): boolean {
  return event.dataTransfer?.types.includes(TYPE) ?? false;
}

/** The dragged project, once dropped. */
export function droppedProject(event: DragEvent): ProjectId | null {
  return event.dataTransfer?.getData(TYPE) || null;
}
