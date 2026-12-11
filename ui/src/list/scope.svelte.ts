// What the panel beside the project rail shows (docs/specs/project-rail.md):
// Home (what waits in every project), one group (its Coordinator and its
// projects' tasks) or the window's project. The rail sets it; it is kept in
// the page's storage, so a reload shows the same panel.

import type { GroupId } from "../lib/protocol";

export type Scope = "home" | { group: GroupId } | "project";

const KEY = "ovra.list.scope";

function read(): Scope {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? '"project"');
    if (value === "home") return "home";
    if (value && typeof value === "object" && typeof (value as { group?: unknown }).group === "string")
      return { group: (value as { group: string }).group };
  } catch {
    // Nothing kept: the window's project.
  }
  return "project";
}

class PanelScope {
  value = $state<Scope>(read());

  set(scope: Scope): void {
    this.value = scope;
    try {
      localStorage.setItem(KEY, JSON.stringify(scope));
    } catch {
      // No storage: the choice lasts this page.
    }
  }

  /** The group the panel shows, if it shows one. */
  get group(): GroupId | null {
    return typeof this.value === "object" ? this.value.group : null;
  }
}

export const panelScope = new PanelScope();
