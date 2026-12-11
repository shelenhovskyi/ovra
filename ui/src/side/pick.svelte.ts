// The part of a split task whose changes the side shows, picked by its chip
// or by the task's "Show changes" (docs/specs/keep-all-parts.md): one for the
// window, as the side is.

import { SvelteSet } from "svelte/reactivity";
import type { SessionId } from "../lib/protocol";

export const sidePick = $state<{ part: SessionId | null }>({ part: null });

/**
 * Tasks whose Files, Git and Terminal the person sent back to the project from an agent's folder
 * (agent-folder.ts); picking an agent again takes the task out.
 */
export const folderToProject = new SvelteSet<SessionId>();
