import { describe, expect, it, vi } from "vitest";
import { connectTauri } from "./transport";

const tauri = vi.hoisted(() => {
  /** The window's channel the transport handed to `ovra_subscribe`. */
  const state: { channel: ((message: unknown) => void) | null } = { channel: null };
  const invoke = vi.fn(async (command: string, args?: unknown): Promise<unknown> => {
    if (command === "ovra_subscribe") {
      state.channel = (args as { channel: { onmessage: (message: unknown) => void } }).channel.onmessage;
      return null;
    }
    return "/work/picked";
  });
  return { invoke, state };
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: tauri.invoke,
  Channel: class {
    constructor(public onmessage: (message: unknown) => void) {}
  },
}));

/** The window's label, as Tauri tells the page. */
const label = (name: string) => {
  (window as { __TAURI_INTERNALS__?: unknown }).__TAURI_INTERNALS__ = { metadata: { currentWindow: { label: name } } };
};
label("main");

/** Sends `message` on the window's channel, as the app does. */
const send = (message: unknown) => tauri.state.channel?.(message);
describe("the Tauri transport", () => {
  it("picks a folder through the window's own command", async () => {
    const transport = connectTauri();
    expect(await transport.pickFolder?.()).toBe("/work/picked");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_pick_folder");
  });

  it("saves an export and picks an import through the window's own commands", async () => {
    const transport = connectTauri();
    expect(await transport.saveExport?.("ovra-1.ovra")).toBe("/work/picked");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_save_export", { name: "ovra-1.ovra" });
    await transport.pickImport?.();
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_pick_import");
  });

  it("turns the app's refusal of an export or import into an error with its words", async () => {
    const transport = connectTauri();
    const usual = tauri.invoke.getMockImplementation();
    if (!usual) throw new Error("no usual invoke");
    const refusals: Record<string, string> = {
      ovra_save_export: "That export is gone; export again.",
      ovra_pick_import: "Not a file.",
    };
    tauri.invoke.mockImplementation(async (command, args) => {
      const refusal = refusals[command];
      if (refusal) throw refusal;
      return usual(command, args);
    });
    try {
      await expect(transport.saveExport?.("ovra-1.ovra")).rejects.toThrow("That export is gone; export again.");
      await expect(transport.pickImport?.()).rejects.toThrow("Not a file.");
    } finally {
      tauri.invoke.mockImplementation(usual);
    }
  });

  it("hands the app's drops to listeners, until they unsubscribe", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const dropped: unknown[] = [];
    const off = transport.onDrop?.((drop) => dropped.push(drop));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    const drop = { id: "d1", paths: ["/work/app"], x: 10, y: 20 };
    send({ drop });
    off?.();
    send({ drop: { ...drop, id: "d2" } });
    expect(dropped).toEqual([drop]);
  });

  it("keeps folders to open until the window listens for them", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    const first = [{ folder: "/work/app", file: null }];
    send({ open: first });
    const heard: unknown[] = [];
    transport.onOpenPaths?.((targets) => heard.push(targets));
    const second = [{ folder: "/work/app", file: "src/a.ts" }];
    send({ open: second });
    expect(heard).toEqual([first, second]);
  });

  it("hands ovra:// links over in order, keeping the ones that came before a listener", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ link: { kind: "task", id: "s1" } });
    const heard: unknown[] = [];
    transport.onOpenLink?.((link) => heard.push(link));
    send({ link: { kind: "clone", url: "https://github.com/a/b" } });
    expect(heard).toEqual([
      { kind: "task", id: "s1" },
      { kind: "clone", url: "https://github.com/a/b" },
    ]);
  });

  it("takes a part of the screen only where the app says it can, and nothing when cancelled", async () => {
    expect(connectTauri().captureScreen).toBeUndefined();
    (window as { __OVRA_CAPTURE__?: boolean }).__OVRA_CAPTURE__ = true;
    try {
      tauri.state.channel = null;
      const transport = connectTauri();
      const takes = async (bytes: ArrayBuffer) => {
        const real = tauri.invoke.getMockImplementation();
        tauri.invoke.mockImplementation(async (command, args) =>
          command === "ovra_capture" ? bytes : real?.(command, args),
        );
        try {
          return await transport.captureScreen?.();
        } finally {
          if (real) tauri.invoke.mockImplementation(real);
        }
      };
      const shot = await takes(new Uint8Array([137, 80]).buffer);
      expect(shot?.type).toBe("image/png");
      expect(shot?.name).toMatch(/^Screenshot .*\.png$/);
      expect(shot?.size).toBe(2);
      expect(await takes(new ArrayBuffer(0))).toBeNull();
    } finally {
      delete (window as { __OVRA_CAPTURE__?: boolean }).__OVRA_CAPTURE__;
    }
  });

  it("hands files out only where the app says it can", async () => {
    expect(connectTauri().filesOut).toBeUndefined();
    (window as { __OVRA_FILES_OUT__?: boolean }).__OVRA_FILES_OUT__ = true;
    try {
      tauri.state.channel = null;
      const out = connectTauri().filesOut;
      await out?.copyFiles("p1", ["src/a.ts"]);
      expect(tauri.invoke).toHaveBeenCalledWith("ovra_copy_files", { project: "p1", paths: ["src/a.ts"] });
      await out?.pickApp?.();
      expect(tauri.invoke).toHaveBeenCalledWith("ovra_pick_app");
      await out?.dragOut("p1", ["b.png"]);
      expect(tauri.invoke).toHaveBeenCalledWith("ovra_drag_out", { project: "p1", paths: ["b.png"] });
      const heard: unknown[] = [];
      const off = out?.onDragOut((phase) => heard.push(phase));
      send({ dragOutStart: true });
      send({ dragOutEnd: true });
      send({ dragOutFailed: "the window is gone" });
      off?.();
      send({ dragOutEnd: true });
      expect(heard).toEqual(["start", "end", { failed: "the window is gone" }]);
    } finally {
      delete (window as { __OVRA_FILES_OUT__?: boolean }).__OVRA_FILES_OUT__;
    }
  });

  it("takes the core's frames from the window's own channel", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const seen: unknown[] = [];
    transport.onEvent((event) => seen.push(event));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ frame: JSON.stringify({ event: { type: "info.ready" } }) });
    // A status for the window is not a frame.
    send({ sshStatus: { id: "abc", state: "open" } });
    // Events that came within one frame arrive as one message, in order.
    const resync = (skipped: number) => JSON.stringify({ event: { type: "info.resync", data: { skipped } } });
    send({ frames: [resync(1), resync(2)] });
    expect(seen).toEqual([
      { type: "info.ready" },
      { type: "info.resync", data: { skipped: 1 } },
      { type: "info.resync", data: { skipped: 2 } },
    ]);
  });

  it("follows a drag from outside as the app reports it, and its end", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const seen: unknown[] = [];
    const off = transport.onDragOver?.((at) => seen.push(at));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    const over = (dragOver: unknown) => send({ dragOver });
    over({ x: 10, y: 20 });
    over(null);
    off?.();
    over({ x: 30, y: 40 });
    expect(seen).toEqual([{ x: 10, y: 20 }, null]);
  });

  it("imports a drop by its id through the window's own command", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    // After the window subscribed, so the next answer is the import's.
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    tauri.invoke.mockResolvedValueOnce({ kind: "copied", paths: ["src/a.png"], skipped_links: [] });
    const done = await transport.importDrop?.("d1", "p1", "src", "ask");
    expect(done).toEqual({ kind: "copied", paths: ["src/a.png"], skipped_links: [] });
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_import_drop", {
      dropId: "d1",
      project: "p1",
      targetDir: "src",
      clash: "ask",
    });
    tauri.invoke.mockRejectedValueOnce("That drop is over. Drop the files again.");
    await expect(transport.importDrop?.("d1", "p1", "src", "ask")).rejects.toThrow("That drop is over");
  });

  it("hands menu bar picks to listeners, until they unsubscribe", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const picked: string[] = [];
    const off = transport.onMenu?.((command) => picked.push(command));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ menu: "settings.open" });
    off?.();
    send({ menu: "palette.search" });
    expect(picked).toEqual(["settings.open"]);
  });

  it("opens a remote machine's window from the laptop's own", async () => {
    const transport = connectTauri();
    expect(transport.remote).toBeUndefined();
    await transport.openRemote?.({ id: "abc", name: "Build" });
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_remote_show", { id: "abc" });
  });

  it("hears every machine's link, including ones sent before it listened, and restarts one", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    const mismatch = { state: "failed", reason: "version_mismatch", details: null };
    send({ sshStatus: { id: "abc", ...mismatch } });
    const seen: unknown[] = [];
    transport.onRemoteLinks?.((id, link) => seen.push([id, link]));
    send({ sshStatus: { id: "zzz", state: "open", reason: null, details: null } });
    expect(seen).toEqual([
      ["abc", mismatch],
      ["zzz", { state: "open", reason: null, details: null }],
    ]);
    await transport.restartRemote?.("abc");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_remote_restart", { id: "abc" });
    const progress: unknown[] = [];
    transport.onInstallProgress?.((id, sent, total) => progress.push([id, sent, total]));
    send({ sshInstall: { id: "abc", sent: 1, total: 2 } });
    expect(progress).toEqual([["abc", 1, 2]]);
    await transport.installRemote?.("abc");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_remote_install", { id: "abc" });
  });
});

describe("extension screens", () => {
  it("opens, places and closes them through the window's own commands and hears what they did", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const heard: unknown[] = [];
    const off = transport.screens?.onMessage((message) => heard.push(message));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    const at = { x: 1, y: 2, width: 3, height: 4 };
    const open = { project: "p1", path: "a.csv", ext: "acme.csv-table", text: null, theme: {}, at };
    await transport.screens?.open(open);
    await transport.screens?.place(1, null);
    await transport.screens?.close(1);
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_screen_open", open);
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_screen_place", { n: 1, at: null });
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_screen_close", { n: 1 });
    send({ screen: { n: 1, changed: "x" } });
    off?.();
    send({ screen: { n: 1, changed: "y" } });
    expect(heard).toEqual([{ n: 1, changed: "x" }]);
  });
});

describe("Ovra outside its window", () => {
  it("tells the app what waits, the person's shortcut and the window's size, and passes on refusals", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const attention = {
      icon: true,
      badge: true,
      dark: true,
      tasks: [
        {
          key: "tool:1",
          project: "",
          title: "Fix login",
          line: "Run ls",
          state: "needs" as const,
          ask: "ls",
          kind: null,
          question: null,
        },
      ],
      projects: [],
      current: "",
    };
    tauri.invoke.mockResolvedValueOnce(null);
    await transport.setAttention?.(attention);
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_attention", { attention });
    tauri.invoke.mockRejectedValueOnce("Another app uses Alt+Space. Choose other keys.");
    await expect(transport.setGlobalShortcut?.("Alt+Space")).rejects.toThrow("Another app uses Alt+Space");
    tauri.invoke.mockResolvedValueOnce(null);
    await transport.setGlobalShortcut?.(null);
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_global_shortcut", { keys: null });
    tauri.invoke.mockResolvedValueOnce(null);
    await transport.setZoom?.(1.25);
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_zoom", { scale: 1.25 });
    tauri.invoke.mockResolvedValueOnce(null);
    await transport.setEditKeys?.("acvxz");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_edit_keys", { keys: "acvxz" });
    tauri.invoke.mockResolvedValueOnce(null);
    await transport.openPreview?.("http://localhost:5173/");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_preview_open", { url: "http://localhost:5173/" });
    tauri.invoke.mockRejectedValueOnce("Ovra opens only dev servers on this computer in a window.");
    await expect(transport.openPreview?.("http://example.com:80/")).rejects.toThrow("dev servers");
  });

  it("hands the need picked in the icon's menu to listeners", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const picked: string[] = [];
    const off = transport.onOpenNeed?.((key) => picked.push(key));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ need: "tool:1" });
    off?.();
    send({ need: "tool:2" });
    expect(picked).toEqual(["tool:1"]);
  });

  it("hands Allow or Deny picked in the icon's menu to listeners", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const answers: unknown[] = [];
    const off = transport.onAnswerNeed?.((key, allow) => answers.push([key, allow]));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ answer: { key: "tool:1", allow: true } });
    send({ answer: { key: "tool:2", allow: false } });
    off?.();
    send({ answer: { key: "tool:3", allow: true } });
    expect(answers).toEqual([
      ["tool:1", true],
      ["tool:2", false],
    ]);
  });

  it("hands a question's answer and words for a Coordinator picked in the panel to listeners", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    const heard: unknown[] = [];
    const offReply = transport.onReplyNeed?.((key, text) => heard.push(["reply", key, text]));
    const offTell = transport.onTell?.((project, text) => heard.push(["tell", project, text]));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ reply: { key: "question:t:1", text: "No" } });
    send({ tell: { project: "p1", text: "Add dark mode" } });
    offReply?.();
    offTell?.();
    send({ reply: { key: "question:t:1", text: "Yes" } });
    expect(heard).toEqual([
      ["reply", "question:t:1", "No"],
      ["tell", "p1", "Add dark mode"],
    ]);
  });

  it("shows the app's notifications and hands back what the person pressed", async () => {
    tauri.state.channel = null;
    const transport = connectTauri();
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    tauri.invoke.mockResolvedValueOnce("default");
    expect(await transport.notices?.permission()).toBe("default");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_notice", { call: { kind: "permission" } });
    tauri.invoke.mockResolvedValueOnce(null);
    await transport.notices?.show({ tag: "need:s1", title: "Fix login", body: "Run ls", ask: "p1" });
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_notice", {
      call: { kind: "show", tag: "need:s1", title: "Fix login", body: "Run ls", ask: "p1" },
    });
    tauri.invoke.mockRejectedValueOnce("macOS did not show the notification: not allowed");
    await expect(transport.notices?.close("need:s1")).rejects.toThrow("not allowed");
    const pressed: unknown[] = [];
    transport.notices?.onPressed((p) => pressed.push(p));
    send({ notice: { tag: "need:s1", ask: "p1", action: "allow" } });
    expect(pressed).toEqual([{ tag: "need:s1", ask: "p1", action: "allow" }]);
  });
});

describe("a remote machine's Tauri window", () => {
  const remoteWindow = () => {
    tauri.state.channel = null;
    (window as { __OVRA_REMOTE__?: unknown }).__OVRA_REMOTE__ = { id: "abc", name: "Build" };
    label("ssh-abc");
    try {
      return connectTauri();
    } finally {
      delete (window as { __OVRA_REMOTE__?: unknown }).__OVRA_REMOTE__;
      label("main");
    }
  };

  it("refuses to pass for the laptop's window without the machine's identity", () => {
    label("ssh-abc");
    try {
      expect(() => connectTauri()).toThrow("which machine");
    } finally {
      label("main");
    }
  });

  it("has no folder dialog, drops or remote windows of its own", () => {
    const transport = remoteWindow();
    expect(transport.remote?.machine).toEqual({ id: "abc", name: "Build" });
    expect(transport.pickFolder).toBeUndefined();
    expect(transport.onDrop).toBeUndefined();
    expect(transport.importDrop).toBeUndefined();
    expect(transport.openRemote).toBeUndefined();
    expect(transport.setAttention).toBeUndefined();
    expect(transport.setGlobalShortcut).toBeUndefined();
    expect(transport.openPreview).toBeUndefined();
    expect(transport.onOpenNeed).toBeUndefined();
    expect(transport.onAnswerNeed).toBeUndefined();
    expect(transport.onReplyNeed).toBeUndefined();
    expect(transport.onTell).toBeUndefined();
    expect(transport.notices).toBeUndefined();
    expect(transport.screens).toBeUndefined();
    expect(transport.filesOut).toBeUndefined();
  });

  it("follows its own machine's link only", async () => {
    const transport = remoteWindow();
    const seen: unknown[] = [];
    transport.remote?.onLink((link) => seen.push(link.state));
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    send({ sshStatus: { id: "abc", state: "open", reason: null, details: null } });
    send({ sshStatus: { id: "zzz", state: "failed", reason: "auth_failed", details: null } });
    send({ sshStatus: { id: "abc", state: "closed", reason: "exited", details: "bye" } });
    expect(seen).toEqual(["connecting", "open", "closed"]);
  });

  it("opens links through the app, which checks them, not through the machine", async () => {
    const transport = remoteWindow();
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    tauri.invoke.mockClear();
    tauri.invoke.mockResolvedValueOnce(null);
    expect(await transport.call({ method: "open.url", params: { url: "https://example.com" } })).toEqual({
      type: "ok",
    });
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_open_url", { url: "https://example.com" });
    expect(tauri.invoke).not.toHaveBeenCalledWith("ovra_call", expect.anything());
    tauri.invoke.mockRejectedValueOnce("Ovra opens only web links that do not point at this computer.");
    await expect(transport.call({ method: "open.url", params: { url: "http://10.0.0.1" } })).rejects.toThrow(
      "only web links",
    );
  });

  it("asks the app to reconnect, disconnect and stop its own machine, and restarts none", async () => {
    const transport = remoteWindow();
    await vi.waitFor(() => expect(tauri.state.channel).not.toBeNull());
    transport.remote?.disconnect();
    transport.remote?.stop();
    transport.remote?.reconnect();
    await vi.waitFor(() => expect(tauri.invoke).toHaveBeenCalledWith("ovra_remote_reconnect"));
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_remote_disconnect");
    expect(tauri.invoke).toHaveBeenCalledWith("ovra_remote_stop");
    expect(transport.restartRemote).toBeUndefined();
    expect(transport.onRemoteLinks).toBeUndefined();
    expect(transport.installRemote).toBeUndefined();
  });
});
