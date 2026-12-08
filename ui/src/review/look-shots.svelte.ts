// A task's before and after pictures (`shotPair`) for the Look window and
// the card at the end of its conversation: the screenshots its agents took
// (browser, simulator, preview), listed again whenever the core says a review
// changed, each picture fetched once.

import type { ReviewInbox } from "../inbox/reviews.svelte";
import type { SessionId, ShotInfo } from "../lib/protocol";
import { shotPair } from "./look-list";

export type Shot = ShotInfo & { session: SessionId };

export class TaskShots {
  #listed = $state<{ for: string; list: Shot[] } | null>(null);
  /** Pictures by `session:id` as `data:` URLs; "" while loading, "failed" when the core no longer keeps one. */
  #images = $state<Record<string, string>>({});

  constructor(
    private readonly inbox: ReviewInbox,
    private readonly sessions: () => SessionId[],
  ) {}

  /** The first and the last picture; both null without any. */
  get pair(): { before: Shot | null; after: Shot | null } {
    const key = this.sessions().join(" ");
    return shotPair(this.#listed?.for === key ? this.#listed.list : []) as { before: Shot | null; after: Shot | null };
  }

  /** `shot` as a `data:` URL; "" until it loaded, "failed" when it is gone. Fetches it on first ask. */
  src(shot: Shot): string {
    const key = `${shot.session}:${shot.id}`;
    const known = this.#images[key];
    if (known !== undefined) return known;
    queueMicrotask(() => {
      if (key in this.#images) return;
      this.#images[key] = "";
      this.inbox.shot(shot.session, shot.id).then(
        (url) => (this.#images[key] = url),
        () => (this.#images[key] = "failed"),
      );
    });
    return "";
  }

  /** Lists the pictures; call it from an effect: it reads again when a review changes. Returns its cleanup. */
  watch(): () => void {
    const all = this.sessions();
    const key = all.join(" ");
    void this.inbox.changes;
    let live = true;
    void Promise.all(
      all.map((session) =>
        this.inbox.shots(session).then(
          (list) => list.map((s): Shot => ({ ...s, session })),
          // No browser here, or an older core: no pictures.
          (): Shot[] => [],
        ),
      ),
    ).then((lists) => {
      if (live) this.#listed = { for: key, list: lists.flat() };
    });
    return () => {
      live = false;
    };
  }
}
