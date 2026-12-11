// In-app notifications (toasts) and, while Ovra is in the background, system
// notifications (`system.svelte.ts`).

import { withoutSecrets } from "../kit/secrets";
import { type SystemNotifications, webNotifications } from "./system.svelte";

type Level = "info" | "attention" | "error";

export type Toast = {
  id: number;
  /** A later toast with the same key replaces this one; `dismissKey` removes it. */
  key?: string;
  level: Level;
  text: string;
  action?: { label: string; run: () => void };
  /** It points to a task's changes: it goes once nothing waits there. */
  review?: boolean;
  /** The task's name `text` starts with: drawn on its own, cut short before the rest is. */
  subject?: string;
  /**
   * The tasks it is about, by the session of each one's row in the list (a
   * task's coordinator, or its one agent): while all of them can be seen,
   * in the list or open, the window shows no toast.
   */
  about?: string[];
};

/** How long an `info` toast stays. `attention` and `error` stay until dismissed or resolved. */
export const INFO_MS = 6000;
const MAX_TOASTS = 4;

export class Notifier {
  toasts = $state<Toast[]>([]);
  /**
   * The newest request for approval and what it asks, in the toast's words: said by
   * itself where the approvals toast steps aside, since a card in sight is not heard.
   */
  asked = $state<{ id: string; text: string } | null>(null);
  private nextId = 1;
  private readonly timers = new Map<number, ReturnType<typeof setTimeout>>();

  constructor(readonly system: SystemNotifications = webNotifications()) {}

  /** `system`: false only updates the toast (a count that went down), never a system notification. */
  notify(toast: Omit<Toast, "id">, title = "Ovra", system = true): void {
    // A toast has no Show: a key or access code in it stays dots (kit/secrets.ts).
    toast = { ...toast, text: withoutSecrets(toast.text) };
    if (toast.key) {
      for (const old of this.toasts) if (old.key === toast.key) this.dismiss(old.id);
      if (system) this.system.close(toast.key);
    }
    const id = this.nextId++;
    if (system && this.system.permission() === "granted" && !this.system.inForeground()) {
      const thread = toast.about?.[0];
      this.system.show(
        title,
        toast.text,
        toast.key ?? `ovra-${id}`,
        () => toast.action?.run(),
        thread ? { thread } : undefined,
      );
    }
    let toasts = [...this.toasts, { ...toast, id }];
    while (toasts.length > MAX_TOASTS) {
      const oldest = toasts.find((t) => t.level === "info") ?? toasts[0];
      if (oldest) this.clearTimer(oldest.id);
      toasts = toasts.filter((t) => t !== oldest);
    }
    this.toasts = toasts;
    if (toast.level === "info") this.arm(id);
  }

  /**
   * The pointer or the focus is on toast `id`: it stays while there (WCAG 2.2.1),
   * so a slow hand or a switch can still reach its button.
   */
  hold(id: number): void {
    this.clearTimer(id);
  }

  /** The pointer and the focus left toast `id`: an info toast gets its whole time again. */
  release(id: number): void {
    if (this.toasts.some((t) => t.id === id && t.level === "info")) this.arm(id);
  }

  private arm(id: number): void {
    this.clearTimer(id);
    this.timers.set(
      id,
      setTimeout(() => this.dismiss(id), INFO_MS),
    );
  }

  dismiss(id: number): void {
    this.clearTimer(id);
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  /** Also takes back its system notification: what it was about is over. */
  dismissKey(key: string): void {
    for (const toast of this.toasts) if (toast.key === key) this.dismiss(toast.id);
    this.system.close(key);
  }

  private clearTimer(id: number): void {
    clearTimeout(this.timers.get(id));
    this.timers.delete(id);
  }
}

type Box = Pick<DOMRect, "top" | "bottom" | "left" | "right">;

/** Whether two boxes share any area; an empty box (nothing laid out) shares none. */
export function overlaps(a: Box, b: Box): boolean {
  const empty = (box: Box) => box.bottom <= box.top || box.right <= box.left;
  if (empty(a) || empty(b)) return false;
  return a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
}
