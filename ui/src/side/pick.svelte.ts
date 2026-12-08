// The part of a split task whose changes the side shows, picked by its chip
// or by the task's "Show changes" (docs/specs/keep-all-parts.md): one for the
// window, as the side is. `centre`: a part the person opened in the centre
// once from its row's menu, though its agents open beside (ListShell leaves it there).

import type { SessionId } from "../lib/protocol";

export const sidePick = $state<{ part: SessionId | null; centre: SessionId | null }>({ part: null, centre: null });
