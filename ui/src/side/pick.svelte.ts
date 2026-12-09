// The part of a split task whose changes the side shows, picked by its chip
// or by the task's "Show changes" (docs/specs/keep-all-parts.md): one for the
// window, as the side is.

import type { SessionId } from "../lib/protocol";

export const sidePick = $state<{ part: SessionId | null }>({ part: null });
