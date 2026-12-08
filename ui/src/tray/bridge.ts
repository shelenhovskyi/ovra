// The menu-bar panel's one way to the app (`app/src/tray_panel.rs`): it hears
// what the window said (`Attention`) on its own channel and hands picks back.
// It never reaches the core; the app checks each pick against what it showed.

import type { Attention } from "../lib/transport";

/** What the panel may ask the app for. */
export type TrayPick =
  | { pick: "need"; key: string }
  | { pick: "answer"; key: string; allow: boolean }
  | { pick: "reply"; key: string; text: string }
  | { pick: "tell"; project: string; text: string }
  | { pick: "open" }
  | { pick: "settings" }
  | { pick: "close" }
  | { pick: "quit" }
  | { pick: "size"; height: number };

export interface TrayBridge {
  /** Calls `listener` with each new word of the window, the last one first. */
  onAttention(listener: (attention: Attention) => void): void;
  /** Calls `listener` each time the panel opens under the icon. */
  onShown(listener: () => void): void;
  pick(pick: TrayPick): Promise<void>;
}

/** The bridge inside the desktop app. */
export function appBridge(): TrayBridge {
  const listeners = new Set<(attention: Attention) => void>();
  const shown = new Set<() => void>();
  let last: Attention | null = null;
  const ready = import("@tauri-apps/api/core").then(async (core) => {
    const channel = new core.Channel<{ attention?: Attention; shown?: true }>((message) => {
      if (message.shown) for (const listener of shown) listener();
      if (!message.attention) return;
      last = message.attention;
      for (const listener of listeners) listener(message.attention);
    });
    await core.invoke("ovra_tray_ready", { channel });
    return core.invoke;
  });
  return {
    onAttention(listener) {
      listeners.add(listener);
      if (last) listener(last);
    },
    onShown(listener) {
      shown.add(listener);
    },
    pick: (pick) => ready.then((invoke) => invoke<void>("ovra_tray_pick", { pick })),
  };
}
