// System notifications: the app's own where it has them (macOS: the system
// asks the person once, a task's newer notification replaces its older one,
// a single request or question carries its buttons and a Reply field), else the page's standard
// `Notification` (the desktop app provides one through its notification
// plugin elsewhere). Settings > General turns them off; they are on by
// default.

import { ARM_MS } from "../approvals/queue.svelte";
import { withoutSecrets } from "../kit/secrets";
import type { AppNotices, NoticeButton, NoticePermission, NoticePressed, Transport } from "../lib/transport";

export type Permission = NoticePermission;

/** What a notification may carry besides its words. */
export type More = {
  /** Notifications of one thread are grouped: the task's lead session. */
  thread?: string;
  /** The one request or question it is about: a press on a button or a reply answers it with `answer`. */
  ask?: NoticeAsk;
};

/** A press on the button at a place, or words typed in the Reply field. */
export type NoticeAnswer = { button: number } | { text: string };

export type NoticeAsk = {
  id: string;
  buttons: NoticeButton[];
  reply?: boolean;
  answer: (answer: NoticeAnswer) => void;
};

export interface SystemNotifications {
  permission(): Permission;
  /** Asks the person. Unless `asksItself`, this must run from a click or key press. */
  request(): Promise<Permission>;
  show(title: string, body: string, tag: string, onClick: () => void, more?: More): void;
  /** Takes back the notification shown with this tag, if it is still there. */
  close(tag: string): void;
  /** Whether Ovra is the window the person looks at. */
  inForeground(): boolean;
  /** The system asks the person on its own, without a click: Ovra asks when something first needs them. */
  asksItself?: boolean;
  /** Opens the system's notification settings at Ovra's page, where the app can. */
  openSettings?(): void;
}

const KEY = "ovra.notify.prefs";

/** Whether the person wants system notifications (Settings > General). */
class NotifyPrefs {
  #system = $state(true);

  constructor(private readonly storage: Pick<Storage, "getItem" | "setItem"> | null) {
    try {
      const stored: unknown = JSON.parse(storage?.getItem(KEY) ?? "null");
      if (typeof stored === "object" && stored !== null && "system" in stored) this.#system = stored.system !== false;
    } catch {
      // Unreadable: the default.
    }
  }

  get system(): boolean {
    return this.#system;
  }

  set system(on: boolean) {
    this.#system = on;
    try {
      this.storage?.setItem(KEY, JSON.stringify({ system: on }));
    } catch {
      // Kept until the window closes.
    }
  }
}

function storage(): Pick<Storage, "getItem" | "setItem"> | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export const notifyPrefs = new NotifyPrefs(storage());

/** Whether the window is the one the person looks at. */
function inForeground(): boolean {
  return document.visibilityState === "visible" && document.hasFocus();
}

/** The page's `Notification`; it has no buttons, and a click on one may not reach the page. */
export function webNotifications(): SystemNotifications {
  const api = () => (typeof Notification === "undefined" ? undefined : Notification);
  const open = new Map<string, Notification>();
  return {
    permission: () => api()?.permission ?? "unsupported",
    request: async () => {
      const notification = api();
      if (!notification) return "unsupported";
      await notification.requestPermission();
      // Read it back: the desktop app's stand-in may answer with other words.
      return notification.permission;
    },
    show: (title, body, tag, onClick) => {
      const notification = api();
      if (!notification) return;
      // The desktop app's stand-in hands back an object without `close` or events.
      const shown: Partial<Notification> = new notification(title, {
        body,
        tag,
      });
      open.set(tag, shown as Notification);
      shown.onclose = () => {
        if (open.get(tag) === shown) open.delete(tag);
      };
      shown.onclick = () => {
        window.focus();
        onClick();
        shown.close?.();
      };
    },
    close: (tag) => {
      const shown: Partial<Notification> | undefined = open.get(tag);
      if (typeof shown?.close === "function") shown.close();
      open.delete(tag);
    },
    inForeground,
  };
}

/**
 * The app's notifications, read once at start; where the app says
 * `unsupported` (a build without its bundle, or not macOS), the page's.
 */
export class AppSystemNotifications implements SystemNotifications {
  #permission = $state<Permission | null>(null);
  /** What a press on each shown tag does. */
  private readonly shown = new Map<string, { onClick: () => void; ask?: More["ask"]; at: number }>();
  readonly ready: Promise<void>;

  constructor(
    private readonly notices: AppNotices,
    private readonly web: SystemNotifications = webNotifications(),
  ) {
    this.ready = notices.permission().then(
      (answer) => {
        this.#permission = answer;
      },
      () => {
        this.#permission = "unsupported";
      },
    );
    notices.onPressed((pressed) => this.pressed(pressed));
  }

  private get app(): boolean {
    return this.#permission !== null && this.#permission !== "unsupported";
  }

  get asksItself(): boolean {
    return this.app;
  }

  permission(): Permission {
    if (this.#permission === null) return "default";
    return this.app ? this.#permission : this.web.permission();
  }

  async request(): Promise<Permission> {
    await this.ready;
    if (!this.app) return this.web.request();
    try {
      this.#permission = await this.notices.request();
    } catch {
      // Left as it was.
    }
    return this.permission();
  }

  /** Reads the permission again: the person may have changed it in the system's settings. */
  async refresh(): Promise<void> {
    if (!this.app) return;
    try {
      this.#permission = await this.notices.permission();
    } catch {
      // Left as it was.
    }
  }

  show(title: string, body: string, tag: string, onClick: () => void, more?: More): void {
    if (!this.app) {
      this.web.show(title, body, tag, onClick, more);
      return;
    }
    this.shown.set(tag, { onClick, ask: more?.ask, at: Date.now() });
    const notice = {
      tag,
      title,
      body,
      ...(more?.thread ? { thread: more.thread } : {}),
    };
    const ask = more?.ask;
    const answers = ask ? { ask: ask.id, buttons: ask.buttons, ...(ask.reply ? { reply: true } : {}) } : {};
    void this.notices.show({ ...notice, ...answers }).catch(() => {
      // Read again: a refusal usually means the person turned them off.
      void this.refresh();
    });
  }

  close(tag: string): void {
    if (!this.app) {
      this.web.close(tag);
      return;
    }
    this.shown.delete(tag);
    void this.notices.close(tag).catch(() => {});
  }

  inForeground(): boolean {
    return inForeground();
  }

  openSettings(): void {
    // Read again once the person is back from the settings.
    void this.notices.settings().then(
      () => this.refresh(),
      () => {},
    );
  }

  private pressed(pressed: NoticePressed): void {
    const shown = this.shown.get(pressed.tag);
    if (!shown) return;
    if (pressed.action === "open") {
      shown.onClick();
      return;
    }
    // Only the request this notification offered to answer, never another.
    const ask = shown.ask;
    if (pressed.ask === null || ask?.id !== pressed.ask) return;
    // A press meant for what this notification said a moment ago lands on nothing.
    if (Date.now() - shown.at < ARM_MS) return;
    if (pressed.action === "reply") {
      if (ask.reply && pressed.text.trim() !== "") ask.answer({ text: pressed.text.trim() });
      return;
    }
    if (Number.isInteger(pressed.button) && pressed.button >= 0 && pressed.button < ask.buttons.length)
      ask.answer({ button: pressed.button });
  }
}

/** Only while the person wants them: otherwise shows nothing and says they are off. */
function wanted(system: SystemNotifications): SystemNotifications {
  return {
    permission: () => system.permission(),
    request: () => system.request(),
    // A notification has no Show: a key or access code in it stays dots (kit/secrets.ts).
    show: (title, body, ...rest) => {
      if (notifyPrefs.system) system.show(withoutSecrets(title), withoutSecrets(body), ...rest);
    },
    close: (tag) => system.close(tag),
    inForeground: () => system.inForeground(),
    get asksItself() {
      return system.asksItself;
    },
    ...(system.openSettings ? { openSettings: () => system.openSettings?.() } : {}),
  };
}

const instances = new WeakMap<Transport, { raw: SystemNotifications; wanted: SystemNotifications }>();

function of(transport: Transport) {
  let found = instances.get(transport);
  if (!found) {
    const raw = transport.notices ? new AppSystemNotifications(transport.notices) : webNotifications();
    found = { raw, wanted: wanted(raw) };
    instances.set(transport, found);
  }
  return found;
}

/** The window's system notifications, as the person's setting allows them. */
export function systemNotifications(transport: Transport): SystemNotifications {
  return of(transport).wanted;
}

/** Reads the permission again where the app can: after the window comes to the front. */
export function refreshPermission(transport: Transport): Promise<void> {
  const raw = of(transport).raw;
  return raw instanceof AppSystemNotifications ? raw.refresh() : Promise.resolve();
}
