// "Explain" in Reviews: one read-only research session per
// press (ADR 0013), whose answer is shown beside the diff. The agent only
// explains; nothing it says keeps or discards anything.

import type { ReviewId, ReviewItem } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { type Explanation, explainPrompt, readExplanation } from "./explain";
import { Reading, type ReadingState } from "./reading.svelte";

export type ExplainState = ReadingState<Explanation>;

export class Explainer extends Reading<Explanation> {
  constructor(transport: Transport, diff: (id: ReviewId, path: string) => Promise<{ patch: string }>) {
    super(transport, diff, { prompt: explainPrompt, read: readExplanation, inFolder: false });
  }

  /** Starts explaining `item`, named `task`; does nothing while one runs for it. */
  explain(item: ReviewItem, task: string): Promise<void> {
    return this.start(item, task, "claude");
  }
}
