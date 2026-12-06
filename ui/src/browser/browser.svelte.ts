// The agent browser as the UI knows it: each session's pages and the
// navigations waiting for the person, kept current from `browser.*` events.
// One instance per transport (`sessionBrowsers(transport)`), shared by the
// header button and the pane.

import { SvelteMap } from "svelte/reactivity";
import type { Acting, CoreEvent, PageId, PageInfo, SessionId } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import type { Refusal } from "./refusal";

/** A page wants an origin that is not one of the session's servers. */
export type NavigationAsk = { page: PageId; session: SessionId; origin: string; script?: boolean };

/** How long an agent's step shows on its page, as the caption's fade in PageView. */
export const STEP_SHOWN_MS = 3000;

export class SessionBrowsers {
  /** Open pages by session, in the order the core lists them. */
  readonly pages = new SvelteMap<SessionId, PageInfo[]>();
  /** Navigations waiting for an answer, oldest first. */
  asks = $state<NavigationAsk[]>([]);
  /** Why the browser cannot run, by session: from `browser.status`, or from a call it refused. */
  readonly refusals = new SvelteMap<SessionId, Refusal>();
  /** Counts the `browser.status` asks per session, so only the latest answer counts. */
  private readonly asked = new Map<SessionId, number>();
  /** Whether the pane is shown. */
  shown = $state(false);
  /** A page someone asked the pane to show (Try it), until the pane takes it. */
  wanted = $state<{ session: SessionId; page: PageId } | null>(null);
  /** The agent's latest step on each page while it shows, numbered so the same step twice still shows. */
  readonly acting = new SvelteMap<PageId, Acting & { n: number }>();
  /** The latest step of any agent, for Follow. */
  latest = $state<(Acting & { n: number }) | null>(null);
  /** Whether the pane moves to the page an agent acts on (Follow); on until the person turns it off. */
  follow = $state(true);
  /** The page the person took over, if any: Follow does not move away from it. */
  held = $state<PageId | null>(null);
  private steps = 0;

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  of(session: SessionId): PageInfo[] {
    return this.pages.get(session) ?? [];
  }

  /** Opens `url` in a new page of the session's browser; null when the browser cannot run for it. */
  async open(session: SessionId, url: string): Promise<PageInfo | null> {
    const data = await this.guard(session, async () => {
      const { data } = await this.transport.call({ method: "browser.open", params: { session, url } });
      return data;
    });
    if (!data) return null;
    // The reply may come before or after `browser.pages`.
    const known = this.of(session);
    if (!known.some((p) => p.id === data.id)) this.pages.set(session, [...known, data]);
    return data;
  }

  /** Shows the pane on `page` of `session`. */
  reveal(session: SessionId, page: PageId): void {
    this.wanted = { session, page };
    this.shown = true;
  }

  async close(page: PageInfo): Promise<void> {
    await this.guard(page.session, () => this.transport.call({ method: "browser.close", params: { page: page.id } }));
    this.pages.set(
      page.session,
      this.of(page.session).filter((p) => p.id !== page.id),
    );
  }

  async answer(ask: NavigationAsk, allow: boolean): Promise<void> {
    const { page, origin, script } = ask;
    await this.guard(ask.session, () =>
      this.transport.call({ method: "browser.answer_navigation", params: { page, origin, allow, script } }),
    );
    this.asks = this.asks.filter((a) => a !== ask);
  }

  /** Asks the core whether the session's browser can run, and keeps why not; `keep` keeps a refusal it no longer sees. */
  async check(session: SessionId, keep = false): Promise<void> {
    const mine = (this.asked.get(session) ?? 0) + 1;
    this.asked.set(session, mine);
    try {
      const { data } = await this.transport.call({ method: "browser.status", params: { session } });
      // A later ask answers for now; this one is out of date.
      if (this.asked.get(session) !== mine) return;
      if (data.state === "refused") this.refusals.set(session, { code: data.code, reason: data.reason });
      else if (!keep) this.refusals.delete(session);
    } catch {
      // A lost connection: the next call says why, if it fails.
    }
  }

  /** Runs a call for `session`; `unavailable` is remembered with its code and answers null, other errors are thrown. */
  async guard<T>(session: SessionId, call: () => Promise<T>): Promise<T | null> {
    try {
      return await call();
    } catch (err) {
      if (err instanceof CoreError && err.code === "unavailable") {
        this.refusals.set(session, { code: null, reason: err.error.message });
        await this.check(session, true);
        return null;
      }
      throw err;
    }
  }

  private apply(event: CoreEvent): void {
    if (event.type === "browser.pages") {
      const { session, pages } = event.data;
      this.pages.set(session, pages);
      for (const [page, step] of this.acting)
        if (step.session === session && !pages.some((p) => p.id === page)) this.acting.delete(page);
      // A closed page asks nothing any more.
      this.asks = this.asks.filter((a) => a.session !== session || pages.some((p) => p.id === a.page));
    } else if (event.type === "browser.acting") {
      this.steps += 1;
      const step = { ...event.data, n: this.steps };
      this.acting.set(step.page, step);
      this.latest = step;
      setTimeout(() => {
        if (this.acting.get(step.page)?.n === step.n) this.acting.delete(step.page);
      }, STEP_SHOWN_MS);
    } else if (event.type === "browser.navigation_asked") {
      const ask = event.data;
      const same = (a: NavigationAsk) => a.page === ask.page && a.origin === ask.origin && !a.script === !ask.script;
      if (!this.asks.some(same)) this.asks = [...this.asks, ask];
    }
  }
}

const instances = new WeakMap<Transport, SessionBrowsers>();

export function sessionBrowsers(transport: Transport): SessionBrowsers {
  let browsers = instances.get(transport);
  if (!browsers) {
    browsers = new SessionBrowsers(transport);
    instances.set(transport, browsers);
  }
  return browsers;
}
