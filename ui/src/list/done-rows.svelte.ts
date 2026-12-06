// Which blocks show their finished tasks under the "N done" row: the person's
// choice per project, kept in the page's storage so a reload shows the same.
// Folded unless they opened it.

import type { ProjectId } from "../lib/protocol";

const KEY = "ovra.list.done_open";

function read(): ProjectId[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(value) ? value.filter((id): id is ProjectId => typeof id === "string") : [];
  } catch {
    return [];
  }
}

class DoneRows {
  private open = $state<ProjectId[]>(read());

  /** Tests: every block folded again, as storage is cleared. */
  reset(): void {
    this.open = [];
  }

  isOpen(project: ProjectId): boolean {
    return this.open.includes(project);
  }

  toggle(project: ProjectId): void {
    this.open = this.isOpen(project) ? this.open.filter((id) => id !== project) : [...this.open, project];
    try {
      localStorage.setItem(KEY, JSON.stringify(this.open));
    } catch {
      // No storage: the choice lasts this page.
    }
  }
}

export const doneRows = new DoneRows();
