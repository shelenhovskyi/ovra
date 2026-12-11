// One transport interface for every front end (ADR 0002): Tauri IPC inside
// the desktop window, WebSocket in headless mode. Both carry the same frames.

import type {
  CoreEvent,
  ProjectId,
  ProtocolError,
  Request,
  Response,
  ResponseFor,
  ServerFrame,
  SessionId,
  TaskKind,
} from "./protocol";

/** A failed call; `code` is the core's error code. */
export class CoreError extends Error {
  constructor(readonly error: ProtocolError) {
    super(`${error.code}: ${error.message}`);
  }
  get code() {
    return this.error.code;
  }
}

/**
 * Whether frames can reach the core right now. `refused`: the server is up
 * but no longer accepts this page's token (the core restarted); it is final.
 */
export type ConnectionStatus = "connecting" | "open" | "closed" | "refused";

export interface Transport {
  call<R extends Request>(request: R): Promise<ResponseFor<R>>;
  onEvent(listener: (event: CoreEvent) => void): () => void;
  /** Reports the current status at once, then every change. Absent means always open. */
  onStatus?(listener: (status: ConnectionStatus) => void): () => void;
  /**
   * Asks the person for a folder with the system's dialog and resolves to its
   * path, or null when they cancel. Absent where there is no such dialog
   * (headless mode in a browser).
   */
  pickFolder?(): Promise<string | null>;
  /**
   * Saves the export `name` (`info.export`) where the person picks with the
   * system's Save dialog: that place, or null when they cancel. Absent where
   * there is no such dialog; the exports folder is shown instead.
   */
  saveExport?(name: string): Promise<string | null>;
  /**
   * Asks for an export with the system's Open dialog and keeps it to
   * import: the name `info.import` takes and the file's own name, or null
   * when they cancel. Absent where there is no such dialog.
   */
  pickImport?(): Promise<{ name: string; file: string } | null>;
  /** What the person drops onto the window. Absent where a page cannot see dropped paths. */
  onDrop?(listener: (drop: WindowDrop) => void): () => void;
  /** Where files dragged in from outside the window are, while they are over it; null once they leave or drop. */
  onDragOver?(listener: (at: Point | null) => void): () => void;
  /**
   * Copies the drop `id` into the folder `dir` of `project`. With `"ask"`, a
   * name that exists already copies nothing and comes back in `names`; the
   * drop then waits for the person's answer. Present with `onDrop`.
   */
  importDrop?(id: string, project: ProjectId, dir: string, clash: DropClash): Promise<DropImport>;
  /**
   * Hands the files at the project paths `paths` to other apps as files,
   * the way Finder does: `dragOut` arms a drag of them for the mouse button
   * held down now (call it from `pointerdown`; the app starts the drag from
   * the real mouse event once the pointer moves), and `copyFiles` puts them
   * on the clipboard. A drop of them onto this window comes through
   * `onDrop`; `onDragOut` hears when the drag starts and when it is over.
   * Rejects with the app's words. Absent where the app cannot (a browser,
   * a remote window, other systems for now).
   */
  filesOut?: FilesOut;
  /**
   * Folders and files the person opened Ovra with from outside its window
   * (a launch, the `ovra` command, the Dock). What came before a listener
   * waits for the first one. Laptop's app window only.
   */
  onOpenPaths?(listener: (targets: OpenTarget[]) => void): () => void;
  /**
   * `ovra://` links the person clicked anywhere (`app/src/links.rs`): each
   * only opens and shows. What came before a listener waits for the first
   * one. Laptop's app window only.
   */
  onOpenLink?(listener: (link: OvraLink) => void): () => void;
  /**
   * The `ovra` command for a terminal (`app/src/cli.rs`): `status` resolves
   * to null where the app offers none. Rejects with the app's words.
   * Laptop's app window only.
   */
  shellCommand?: ShellCommand;
  /**
   * Lets the person pick a part of the screen with the system's tool and
   * resolves to it as a PNG file, or null when they cancel. Rejects with the
   * app's words. Absent where the app has no tool. Laptop's app window only.
   */
  captureScreen?(): Promise<File | null>;
  /** Ids of the commands the person picks in the window's menu bar. Absent where there is none. */
  onMenu?(listener: (command: string) => void): () => void;
  /** The remote machine this window shows (ADR 0016); absent in the laptop's own window. */
  remote?: RemoteWindow;
  /** Opens a remote machine in a window of its own, or focuses it. Absent in a remote window. */
  openRemote?(machine: RemoteMachine): Promise<void>;
  /** Every machine's link as the app reports it: the current ones at once, then each change. Laptop's app window only. */
  onRemoteLinks?(listener: (id: string, link: RemoteLink) => void): () => void;
  /** Ends Ovra on machine `id` and starts its installed build, after the person confirmed. Laptop's app window only. */
  restartRemote?(id: string): Promise<void>;
  /** Copies this computer's build of Ovra to machine `id`, after the person confirmed. Laptop's app window only. */
  installRemote?(id: string): Promise<void>;
  /**
   * Tells the app what waits for the person, for its menu-bar icon and Dock
   * badge (`app/src/outside.rs`). Laptop's app window only.
   */
  setAttention?(attention: Attention): Promise<void>;
  /**
   * Open at login and Keep running when closed (Settings > General): reads
   * them, changing them first when `change` names a part. Turning login on
   * turns stay on too. Rejects with the app's words. Laptop's app window only.
   */
  launchSettings?(change?: Partial<LaunchSettings>): Promise<LaunchSettings>;
  /** The keys that bring Ovra up from any app; null turns them off. Rejects with the app's words. Laptop's app window only. */
  setGlobalShortcut?(keys: string | null): Promise<void>;
  /** Opens a dev server's page on this computer (`ServerInfo.host_url`) in a window of its own. Laptop's app window only. */
  openPreview?(url: string): Promise<void>;
  /** Draws the whole window at `scale` (1 is the default size; Settings > General). Absent in a browser tab. */
  setZoom?(scale: number): Promise<void>;
  /**
   * Which editing keys (letters of `acvxz`, with Command) the focused
   * place leaves to the system's Edit menu (`app/src/edit_keys.rs`): copy
   * and paste of text work only that way. Absent in a browser tab.
   */
  setEditKeys?(keys: string): Promise<void>;
  /**
   * Gives the app window its Web Inspector, or takes it away (Settings >
   * Extras, `app/src/devtools.rs`); with `open`, shows it too. False where the
   * build has none. Laptop's app window only.
   */
  setDevtools?(on: boolean, open: boolean): Promise<boolean>;
  /**
   * The app's own system notifications (`app/src/notices.rs`): where they say
   * `unsupported`, the page's `Notification` is used. Laptop's app window only.
   */
  notices?: AppNotices;
  /** Keys of the rows the person picks in the menu-bar icon's menu. Laptop's app window only. */
  onOpenNeed?(listener: (key: string) => void): () => void;
  /** Allow or Deny the person picked for a task's one approval in the menu-bar icon's menu. Laptop's app window only. */
  onAnswerNeed?(listener: (key: string, allow: boolean) => void): () => void;
  /** An answer the person picked for a task's question in the menu-bar panel. Laptop's app window only. */
  onReplyNeed?(listener: (key: string, text: string) => void): () => void;
  /** What the person told a project's Coordinator in the menu-bar panel. Laptop's app window only. */
  onTell?(listener: (project: ProjectId, text: string) => void): () => void;
  /** A press asked over the app's control socket (`app/src/control.rs`). Laptop's app window only. */
  onControl?(listener: (message: ControlMessage) => void): () => void;
  /** How far an install's upload is, in bytes. Laptop's app window only. */
  onInstallProgress?(listener: (id: string, sent: number, total: number) => void): () => void;
  /** Extensions' screens, each a webview of its own laid over a place of this page (`app/src/screens.rs`). Laptop's app window only. */
  screens?: AppScreens;
}

/** A press the person's maintenance agent asked for over the control socket (`docs/specs/control-socket.md`). */
export type ControlMessage = { archive: SessionId } | { unarchive: SessionId } | { close_project: ProjectId };

/** A place on the page, in the window's pixels (CSS pixels times the window's zoom). */
export type ScreenPlace = { x: number; y: number; width: number; height: number };

/** What a screen opens with: its file, the editor's unsaved text of it (or null), Ovra's colour and type tokens, and its place. */
export type ScreenOpen = {
  project: ProjectId;
  path: string;
  ext: string;
  text: string | null;
  theme: Record<string, string>;
  at: ScreenPlace;
};

/** What screen `n` did: its file's new text, a link it asks to open (the person presses it), or it was closed by the app. */
export type ScreenMessage = {
  n: number;
  changed?: string;
  link?: { url: string; host: string };
  closed?: true;
};

export interface AppScreens {
  /** Opens a screen and resolves to its number; rejects with the app's words. */
  open(screen: ScreenOpen): Promise<number>;
  /** Moves screen `n`, or hides it (null) while something is drawn over its place. */
  place(n: number, at: ScreenPlace | null): Promise<void>;
  close(n: number): Promise<void>;
  onMessage(listener: (message: ScreenMessage) => void): () => void;
}

/** What the menu-bar icon and the Dock badge show; the app draws it as it is. */
export type Attention = {
  /** The menu-bar icon is on (Settings > General). */
  icon: boolean;
  /** The Dock badge counts the tasks that need the person. */
  badge: boolean;
  /** The system draws dark: the icon's coloured dot is drawn for a dark menu bar. */
  dark: boolean;
  /** One row per task: those that need the person in the Needs you order, then those at work. */
  tasks: AttentionTask[];
  /** The open projects, for the menu-bar panel's box that tells a Coordinator. */
  projects: { id: ProjectId; name: string }[];
  /** The project the window shows: the box's first pick. */
  current: ProjectId | "";
};

/** A task's row in the menu-bar icon's menu. */
export type AttentionTask = {
  /** Its first waiting entry's key (`Need.key`), or `working:<lead>`; handed back when picked. */
  key: string;
  /** Its project's name while several are open, else "". */
  project: string;
  title: string;
  /** What waits ("Wants to run npm test", "3 approvals"), or how long it has worked ("12 min"). */
  line: string;
  state: "needs" | "review" | "working";
  /** Its one approval's request, spelled out: the menu answers it with Allow or Deny. Null otherwise. */
  ask: string | null;
  /** Its kind of work, for its icon in the menu-bar panel; null until named. */
  kind: TaskKind | null;
  /** Its one question with answers to pick, answered in the menu-bar panel. Null otherwise. */
  question: AttentionQuestion | null;
};

/** A question the menu-bar panel answers with one press. */
export type AttentionQuestion = {
  text: string;
  /** The answers it offers, each sent as it reads. */
  options: string[];
  /** The option the asker suggests. */
  recommended: number | null;
};

/** Whether the person allows system notifications; `default` until they were asked. */
export type NoticePermission = "granted" | "denied" | "default" | "unsupported";

/** One system notification; a later one with the same tag replaces it. */
export type AppNotice = {
  tag: string;
  title: string;
  body: string;
  /** Notifications of one thread are grouped: one per task. */
  thread?: string;
  /** The one request or question it is about: `buttons` and `reply` answer it. */
  ask?: string;
  /** In order; a press names its place. At most four. */
  buttons?: NoticeButton[];
  /** Offers a Reply field. */
  reply?: boolean;
};

/** A notification's button; `destructive` says no (Deny). */
export type NoticeButton = { label: string; destructive?: boolean };

/** What the person pressed on a notification: the notification itself, or one of its buttons. */
export type NoticePressed = { tag: string; ask: string | null } & (
  | { action: "open" }
  | { action: "button"; button: number }
  | { action: "reply"; text: string }
);

export interface AppNotices {
  permission(): Promise<NoticePermission>;
  /** Asks the person; the system shows its question only the first time. */
  request(): Promise<NoticePermission>;
  /** Rejects with what the system said when it refused. */
  show(notice: AppNotice): Promise<void>;
  close(tag: string): Promise<void>;
  /** Opens Ovra's page in the system's notification settings. */
  settings(): Promise<void>;
  onPressed(listener: (pressed: NoticePressed) => void): () => void;
}

/** A remote machine as its window knows it: from the app, never from the machine. */
type RemoteMachine = { id: string; name: string };

/** The link to a remote machine; `reason` and `details` come with `closed` and `failed`. */
export type RemoteLink = {
  /** `stopped`: the person ended Ovra on the machine. */
  state: "connecting" | "open" | "closed" | "failed" | "stopped";
  reason: string | null;
  /** What `ssh` said: the remote machine's own text, to show as plain text only. */
  details: string | null;
};

export interface RemoteWindow {
  machine: RemoteMachine;
  /** Reports the link's state at once, then every change. */
  onLink(listener: (link: RemoteLink) => void): () => void;
  reconnect(): void;
  /** Leaves the machine's Ovra running, with its agents. */
  disconnect(): void;
  /** Ends Ovra on the machine: its agents stop, their sessions stay resumable. */
  stop(): void;
}

/** Keeps the last link state and tells listeners. */
class LinkState {
  private link: RemoteLink = { state: "connecting", reason: null, details: null };
  private listeners = new Set<(link: RemoteLink) => void>();

  set(link: RemoteLink): void {
    this.link = link;
    for (const listener of this.listeners) listener(link);
  }

  on(listener: (link: RemoteLink) => void): () => void {
    this.listeners.add(listener);
    listener(this.link);
    return () => this.listeners.delete(listener);
  }
}

/** Files handed to other apps (`app/src/files_out.rs`). */
export type FilesOut = {
  dragOut(project: ProjectId, paths: string[]): Promise<void>;
  copyFiles(project: ProjectId, paths: string[]): Promise<void>;
  /** Hears the drag start, end, or fail to start (with the app's words). */
  onDragOut(listener: (phase: "start" | "end" | { failed: string }) => void): () => void;
  /** Asks the person for an app with the system's dialog (Open with…): its full path, or null when they cancel. */
  pickApp?(): Promise<string | null>;
};

/** Whether the `ovra` command starts this app, and whether terminals find it. */
export type ShellCommandState = { installed: boolean; on_path: boolean };

/** Ovra between the person's sessions (`app/src/background.rs`). */
export type LaunchSettings = { login: boolean; stay: boolean };

interface ShellCommand {
  status(): Promise<ShellCommandState | null>;
  install(): Promise<ShellCommandState | null>;
  remove(): Promise<ShellCommandState | null>;
}

/** A folder to open as a project and, for a file, its path in it (with `/`). */
export type OpenTarget = { folder: string; file: string | null };

/** What an `ovra://` link opens (`app/src/links.rs`); the app itself answers a link it does not know. */
export type OvraLink =
  | { kind: "task"; id: SessionId }
  | { kind: "project"; id: ProjectId }
  | { kind: "clone"; url: string };

/** A point in the page, in CSS pixels. */
export type Point = { x: number; y: number };

/** A drop onto the window: the dropped paths, where it landed, and the id `importDrop` copies it by. */
export type WindowDrop = Point & { id: string; paths: string[] };

/** What to do with a dropped name that exists already. */
export type DropClash = "ask" | "replace" | "keep_both";

export type DropImport =
  | { kind: "clashes"; names: string[] }
  | { kind: "copied"; paths: string[]; skipped_links: string[] };

/** Sends a serialized frame; replies and events arrive via `deliver`. */
type Wire = (frame: string) => void;

const CLOSED_MESSAGE = "connection to core closed";

/** Matches replies to calls and fans events out. Transport-agnostic. */
export class FrameRouter implements Transport {
  private nextId = 1;
  private pending = new Map<number, { resolve: (r: Response) => void; reject: (e: Error) => void }>();
  private listeners = new Set<(event: CoreEvent) => void>();
  private statusListeners = new Set<(status: ConnectionStatus) => void>();

  constructor(
    private readonly send: Wire,
    private status: ConnectionStatus = "open",
  ) {}

  call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    if (this.status === "closed" || this.status === "refused") return Promise.reject(new Error(CLOSED_MESSAGE));
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve: resolve as (r: Response) => void, reject });
      try {
        this.send(JSON.stringify({ id, ...request }));
      } catch (err) {
        this.pending.delete(id);
        reject(err instanceof Error ? err : new Error(String(err)));
      }
    });
  }

  onEvent(listener: (event: CoreEvent) => void): () => void {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  }

  onStatus(listener: (status: ConnectionStatus) => void): () => void {
    this.statusListeners.add(listener);
    listener(this.status);
    return () => this.statusListeners.delete(listener);
  }

  /** Hands `event` to the listeners as if the core had sent it. */
  emit(event: CoreEvent): void {
    for (const listener of this.listeners) listener(event);
  }

  /** Moves to `status`; closing rejects every pending call. */
  setStatus(status: ConnectionStatus): void {
    if (status === "closed" || status === "refused") this.failAll(new Error(CLOSED_MESSAGE));
    if (status === this.status) return;
    this.status = status;
    for (const listener of this.statusListeners) listener(status);
  }

  deliver(raw: string): void {
    const frame = JSON.parse(raw) as ServerFrame;
    if ("event" in frame) {
      this.emit(frame.event);
      return;
    }
    if (frame.id === null) return;
    const waiter = this.pending.get(frame.id);
    if (!waiter) return;
    this.pending.delete(frame.id);
    if ("result" in frame) waiter.resolve(frame.result);
    else waiter.reject(new CoreError(frame.error));
  }

  failAll(error: Error): void {
    for (const waiter of this.pending.values()) waiter.reject(error);
    this.pending.clear();
  }
}

function inTauri(): boolean {
  return "__TAURI_INTERNALS__" in window;
}

/** What the app sends on a window's channel (`app/src/mailbox.rs`). */
type AppMessage =
  | { frame: string }
  /** Core events that came within one frame, in order. */
  | { frames: string[] }
  | { menu: string }
  | { need: string }
  | { answer: { key: string; allow: boolean } }
  | { reply: { key: string; text: string } }
  | { tell: { project: ProjectId; text: string } }
  | { control: ControlMessage }
  | { notice: NoticePressed }
  | { drop: WindowDrop }
  | { open: OpenTarget[] }
  | { link: OvraLink }
  | { dragOver: Point | null }
  | { dragOutStart: true }
  | { dragOutFailed: string }
  | { dragOutEnd: true }
  | { sshStatus: RemoteLink & { id: string } }
  | { sshInstall: { id: string; sent: number; total: number } }
  | { screen: ScreenMessage };

/** The machine the app said this window shows (`app/src/remote.rs`). */
function appRemote(): RemoteMachine | null {
  const given = (window as { __OVRA_REMOTE__?: RemoteMachine }).__OVRA_REMOTE__;
  if (given && typeof given.id === "string" && typeof given.name === "string") return given;
  // A machine's window without its identity must not pass for the laptop's.
  const label = (window as { __TAURI_INTERNALS__?: { metadata?: { currentWindow?: { label?: unknown } } } })
    .__TAURI_INTERNALS__?.metadata?.currentWindow?.label;
  if (typeof label !== "string" || label.startsWith("ssh-")) {
    throw new Error("This window does not say which machine it shows.");
  }
  return null;
}

/** Files to other apps through `ovra_drag_out` and `ovra_copy_files`; a refusal is an `Error` with the app's words. */
function appFilesOut(
  ready: Promise<<T>(command: string, args?: Record<string, unknown>) => Promise<T>>,
  outListeners: Set<(phase: "start" | "end" | { failed: string }) => void>,
): FilesOut {
  const send = (command: string, project: ProjectId, paths: string[]) =>
    ready
      .then((invoke) => invoke<void>(command, { project, paths }))
      .catch((err: unknown) => {
        throw err instanceof Error ? err : new Error(String(err));
      });
  return {
    dragOut: (project, paths) => send("ovra_drag_out", project, paths),
    copyFiles: (project, paths) => send("ovra_copy_files", project, paths),
    pickApp: () =>
      ready
        .then((invoke) => invoke<string | null>("ovra_pick_app"))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    onDragOut: (listener) => {
      outListeners.add(listener);
      return () => outListeners.delete(listener);
    },
  };
}

/** Asks the app to `command` machine `id`; its refusal is an `Error` with the app's words. */
function mainOnly(
  ready: Promise<<T>(command: string, args?: Record<string, unknown>) => Promise<T>>,
  command: string,
  id: string,
): Promise<void> {
  return ready
    .then((invoke) => invoke<void>(command, { id }))
    .catch((err: unknown) => {
      throw err instanceof Error ? err : new Error(String(err));
    });
}

export function connectTauri(): Transport {
  let router: FrameRouter;
  const machine = appRemote();
  const link = new LinkState();
  const menuListeners = new Set<(command: string) => void>();
  const dropListeners = new Set<(drop: WindowDrop) => void>();
  const overListeners = new Set<(at: Point | null) => void>();
  const outListeners = new Set<(phase: "start" | "end" | { failed: string }) => void>();
  const links = new Map<string, RemoteLink>();
  const linkListeners = new Set<(id: string, link: RemoteLink) => void>();
  const installListeners = new Set<(id: string, sent: number, total: number) => void>();
  const needListeners = new Set<(key: string) => void>();
  const answerListeners = new Set<(key: string, allow: boolean) => void>();
  const replyListeners = new Set<(key: string, text: string) => void>();
  const tellListeners = new Set<(project: ProjectId, text: string) => void>();
  const controlListeners = new Set<(message: ControlMessage) => void>();
  const noticeListeners = new Set<(pressed: NoticePressed) => void>();
  const screenListeners = new Set<(message: ScreenMessage) => void>();
  const openListeners = new Set<(targets: OpenTarget[]) => void>();
  const openWaiting: OpenTarget[][] = [];
  const outsideLinkListeners = new Set<(link: OvraLink) => void>();
  const linksWaiting: OvraLink[] = [];
  // Everything the app tells this window comes on the window's own channel:
  // app events would reach every window, a remote machine's too.
  const ready = import("@tauri-apps/api/core").then(async (core) => {
    const channel = new core.Channel<AppMessage>((message) => {
      if ("frames" in message) for (const frame of message.frames) router.deliver(frame);
      else if ("frame" in message) router.deliver(message.frame);
      else if ("menu" in message) for (const listener of menuListeners) listener(message.menu);
      else if ("need" in message && !machine) for (const listener of needListeners) listener(message.need);
      else if ("answer" in message && !machine)
        for (const listener of answerListeners) listener(message.answer.key, message.answer.allow === true);
      else if ("reply" in message && !machine)
        for (const listener of replyListeners) listener(message.reply.key, String(message.reply.text));
      else if ("tell" in message && !machine)
        for (const listener of tellListeners) listener(message.tell.project, String(message.tell.text));
      else if ("control" in message && !machine) for (const listener of controlListeners) listener(message.control);
      else if ("notice" in message && !machine) for (const listener of noticeListeners) listener(message.notice);
      else if ("link" in message && !machine) {
        if (outsideLinkListeners.size === 0) linksWaiting.push(message.link);
        for (const listener of outsideLinkListeners) listener(message.link);
      } else if ("open" in message && !machine) {
        if (openListeners.size === 0) openWaiting.push(message.open);
        for (const listener of openListeners) listener(message.open);
      } else if ("drop" in message) for (const listener of dropListeners) listener(message.drop);
      else if ("screen" in message && !machine) for (const listener of screenListeners) listener(message.screen);
      // The app follows the drag too, so its position is in CSS pixels on every platform.
      else if ("dragOver" in message) for (const listener of overListeners) listener(message.dragOver);
      else if ("dragOutStart" in message) for (const listener of outListeners) listener("start");
      else if ("dragOutEnd" in message) for (const listener of outListeners) listener("end");
      else if ("dragOutFailed" in message)
        for (const listener of outListeners) listener({ failed: String(message.dragOutFailed) });
      else if ("sshStatus" in message) {
        const { id, state, reason, details } = message.sshStatus;
        if (machine) {
          if (id === machine.id) link.set({ state, reason, details });
        } else {
          links.set(id, { state, reason, details });
          for (const listener of linkListeners) listener(id, { state, reason, details });
        }
      } else if ("sshInstall" in message && !machine) {
        const { id, sent, total } = message.sshInstall;
        for (const listener of installListeners) listener(id, sent, total);
      }
    });
    await core.invoke("ovra_subscribe", { channel });
    return core.invoke;
  });
  router = new FrameRouter((frame) => {
    ready
      .then((invoke) => invoke<string>("ovra_call", { frame }))
      .then((reply) => router.deliver(reply))
      .catch((err: unknown) => router.failAll(err instanceof Error ? err : new Error(String(err))));
  });
  const menu = {
    onMenu: (listener: (command: string) => void) => {
      menuListeners.add(listener);
      return () => menuListeners.delete(listener);
    },
  };
  if (machine) {
    // Links open in this computer's browser through the app, which refuses
    // any that point at this computer: the machine's core cannot open them.
    const call = router.call.bind(router);
    router.call = (<R extends Request>(request: R) =>
      request.method === "open.url"
        ? ready
            .then((invoke) => invoke("ovra_open_url", { url: request.params.url }))
            .then(
              () => ({ type: "ok" }),
              (err: unknown) => {
                throw err instanceof Error ? err : new Error(String(err));
              },
            )
        : call(request)) as typeof router.call;
    const remote: RemoteWindow = {
      machine,
      onLink: (listener) => link.on(listener),
      reconnect: () => void ready.then((invoke) => invoke("ovra_remote_reconnect")),
      disconnect: () => void ready.then((invoke) => invoke("ovra_remote_disconnect")),
      stop: () => void ready.then((invoke) => invoke("ovra_remote_stop")),
    };
    return Object.assign(router, menu, { remote });
  }
  return Object.assign(router, menu, {
    pickFolder: () => ready.then((invoke) => invoke<string | null>("ovra_pick_folder")),
    saveExport: (name: string) =>
      ready
        .then((invoke) => invoke<string | null>("ovra_save_export", { name }))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    pickImport: () =>
      ready
        .then((invoke) => invoke<{ name: string; file: string } | null>("ovra_pick_import"))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    onDrop: (listener: (drop: WindowDrop) => void) => {
      dropListeners.add(listener);
      return () => dropListeners.delete(listener);
    },
    onDragOver: (listener: (at: Point | null) => void) => {
      overListeners.add(listener);
      return () => overListeners.delete(listener);
    },
    importDrop: (id: string, project: ProjectId, dir: string, clash: DropClash) =>
      ready
        .then((invoke) => invoke<DropImport>("ovra_import_drop", { dropId: id, project, targetDir: dir, clash }))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    openRemote: (remote: RemoteMachine) => ready.then((invoke) => invoke<void>("ovra_remote_show", { id: remote.id })),
    onRemoteLinks: (listener: (id: string, link: RemoteLink) => void) => {
      linkListeners.add(listener);
      for (const [id, known] of links) listener(id, known);
      return () => linkListeners.delete(listener);
    },
    restartRemote: (id: string) => mainOnly(ready, "ovra_remote_restart", id),
    installRemote: (id: string) => mainOnly(ready, "ovra_remote_install", id),
    onInstallProgress: (listener: (id: string, sent: number, total: number) => void) => {
      installListeners.add(listener);
      return () => installListeners.delete(listener);
    },
    setAttention: (attention: Attention) => ready.then((invoke) => invoke<void>("ovra_attention", { attention })),
    launchSettings: (change?: Partial<LaunchSettings>) =>
      ready
        .then((invoke) => invoke<LaunchSettings>("ovra_background", { change: change ?? null }))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    setGlobalShortcut: (keys: string | null) =>
      ready
        .then((invoke) => invoke<void>("ovra_global_shortcut", { keys }))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    setZoom: (scale: number) => ready.then((invoke) => invoke<void>("ovra_zoom", { scale })),
    setEditKeys: (keys: string) => ready.then((invoke) => invoke<void>("ovra_edit_keys", { keys })),
    setDevtools: (on: boolean, open: boolean) => ready.then((invoke) => invoke<boolean>("ovra_devtools", { on, open })),
    openPreview: (url: string) =>
      ready
        .then((invoke) => invoke<void>("ovra_preview_open", { url }))
        .catch((err: unknown) => {
          throw err instanceof Error ? err : new Error(String(err));
        }),
    shellCommand: {
      status: () => shellCommand(ready, "status"),
      install: () => shellCommand(ready, "install"),
      remove: () => shellCommand(ready, "remove"),
    },
    onOpenPaths: (listener: (targets: OpenTarget[]) => void) => {
      openListeners.add(listener);
      for (const targets of openWaiting.splice(0)) listener(targets);
      return () => openListeners.delete(listener);
    },
    onOpenLink: (listener: (link: OvraLink) => void) => {
      outsideLinkListeners.add(listener);
      for (const link of linksWaiting.splice(0)) listener(link);
      return () => outsideLinkListeners.delete(listener);
    },
    onOpenNeed: (listener: (key: string) => void) => {
      needListeners.add(listener);
      return () => needListeners.delete(listener);
    },
    onAnswerNeed: (listener: (key: string, allow: boolean) => void) => {
      answerListeners.add(listener);
      return () => answerListeners.delete(listener);
    },
    onReplyNeed: (listener: (key: string, text: string) => void) => {
      replyListeners.add(listener);
      return () => replyListeners.delete(listener);
    },
    onTell: (listener: (project: ProjectId, text: string) => void) => {
      tellListeners.add(listener);
      return () => tellListeners.delete(listener);
    },
    onControl: (listener: (message: ControlMessage) => void) => {
      controlListeners.add(listener);
      return () => controlListeners.delete(listener);
    },
    notices: appNotices(ready, noticeListeners),
    screens: appScreens(ready, screenListeners),
    ...((window as { __OVRA_CAPTURE__?: boolean }).__OVRA_CAPTURE__ === true
      ? { captureScreen: () => captureScreen(ready) }
      : {}),
    ...((window as { __OVRA_FILES_OUT__?: boolean }).__OVRA_FILES_OUT__ === true
      ? { filesOut: appFilesOut(ready, outListeners) }
      : {}),
  });
}

/** A part of the screen through `ovra_capture`: its PNG bytes, none when the person cancelled. */
function captureScreen(
  ready: Promise<<T>(command: string, args?: Record<string, unknown>) => Promise<T>>,
): Promise<File | null> {
  return ready
    .then((invoke) => invoke<ArrayBuffer>("ovra_capture"))
    .then(
      (bytes) => {
        if (bytes.byteLength === 0) return null;
        const at = new Date().toISOString().slice(0, 19).replaceAll(":", "-").replace("T", " at ");
        return new File([bytes], `Screenshot ${at}.png`, { type: "image/png" });
      },
      (err: unknown) => {
        throw err instanceof Error ? err : new Error(String(err));
      },
    );
}

/** The `ovra` command through `ovra_cli`; a refusal is an `Error` with the app's words. */
function shellCommand(
  ready: Promise<<T>(command: string, args?: Record<string, unknown>) => Promise<T>>,
  action: "status" | "install" | "remove",
): Promise<ShellCommandState | null> {
  return ready
    .then((invoke) => invoke<ShellCommandState | null>("ovra_cli", { action }))
    .catch((err: unknown) => {
      throw err instanceof Error ? err : new Error(String(err));
    });
}

/** Extensions' screens through `ovra_screen_*`; a refusal is an `Error` with the app's words. */
function appScreens(
  ready: Promise<<T>(command: string, args?: Record<string, unknown>) => Promise<T>>,
  listeners: Set<(message: ScreenMessage) => void>,
): AppScreens {
  const call = <T>(command: string, args: Record<string, unknown>) =>
    ready
      .then((invoke) => invoke<T>(command, args))
      .catch((err: unknown) => {
        throw err instanceof Error ? err : new Error(String(err));
      });
  return {
    open: (screen) => call<number>("ovra_screen_open", screen),
    place: (n, at) => call<void>("ovra_screen_place", { n, at }),
    close: (n) => call<void>("ovra_screen_close", { n }),
    onMessage: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** The app's notifications through `ovra_notice`; a refusal is an `Error` with the app's words. */
function appNotices(
  ready: Promise<<T>(command: string, args?: Record<string, unknown>) => Promise<T>>,
  listeners: Set<(pressed: NoticePressed) => void>,
): AppNotices {
  const call = <T>(call: Record<string, unknown>) =>
    ready
      .then((invoke) => invoke<T>("ovra_notice", { call }))
      .catch((err: unknown) => {
        throw err instanceof Error ? err : new Error(String(err));
      });
  return {
    permission: () => call<NoticePermission>({ kind: "permission" }),
    request: () => call<NoticePermission>({ kind: "request" }),
    show: (notice) => call<void>({ kind: "show", ...notice }),
    close: (tag) => call<void>({ kind: "close", tag }),
    settings: () => call<void>({ kind: "settings" }),
    onPressed: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
}

/** The part of `WebSocket` the transport uses, so tests can pass a fake. */
export interface SocketLike {
  send(data: string): void;
  /** Ends the socket; one already dropped by `Link.restart` is never heard from again. */
  close?(): void;
  addEventListener(type: "open" | "close", listener: () => void): void;
  addEventListener(type: "message", listener: (event: { data: unknown }) => void): void;
}

const RECONNECT_INITIAL_MS = 250;
const RECONNECT_MAX_MS = 10_000;
/** Failed opens in a row before asking whether the server is refusing us. */
const REFUSED_AFTER = 2;

/** A router over sockets that can be told to start over. */
export type Link = FrameRouter & {
  /**
   * Drops the socket in hand, whatever its state, and opens a new one at
   * once with the retry delay reset. For when the caller knows the socket
   * may be dead without having closed: a phone's socket stays "open" for
   * many seconds after its network went away or the app was put away
   * (`mobile/socket.ts`). Does nothing once `refused`.
   */
  restart(): void;
};

/**
 * Runs the router over sockets from `openSocket`. Frames wait in a queue only
 * while a socket is connecting; after a close, calls fail at once and a new
 * socket is opened after a delay that doubles up to `RECONNECT_MAX_MS` and
 * resets after a successful open.
 *
 * After a reconnect every listener gets an `info.resync`, since events sent
 * while the socket was down are lost. When sockets keep failing to open but
 * `serverUp` says the server answers, the server is refusing the token (the
 * core restarted with a new one): the status becomes `refused` and retrying
 * stops.
 *
 * Only the newest socket counts: one dropped by `restart` may still close
 * or deliver later, and is ignored.
 */
export function connectSocket(openSocket: () => SocketLike, serverUp: () => Promise<boolean>): Link {
  let socket: SocketLike | null = null;
  /** Which socket is the newest: each open counts one up. */
  let current = 0;
  let timer: ReturnType<typeof setTimeout> | null = null;
  let queue: string[] = [];
  let delay = RECONNECT_INITIAL_MS;
  let status: ConnectionStatus = "connecting";
  let everOpen = false;
  let failedOpens = 0;
  const router = new FrameRouter((frame) => {
    if (status === "open") socket?.send(frame);
    else queue.push(frame);
  }, status);
  const setStatus = (next: ConnectionStatus) => {
    status = next;
    router.setStatus(next);
  };

  const retry = () => {
    timer = setTimeout(() => {
      timer = null;
      open();
    }, delay);
    delay = Math.min(delay * 2, RECONNECT_MAX_MS);
  };

  const open = () => {
    setStatus("connecting");
    let opened = false;
    const me = ++current;
    const mine = openSocket();
    socket = mine;
    mine.addEventListener("open", () => {
      if (me !== current) return;
      opened = true;
      failedOpens = 0;
      delay = RECONNECT_INITIAL_MS;
      setStatus("open");
      for (const frame of queue.splice(0)) mine.send(frame);
      if (everOpen) router.emit({ type: "info.resync", data: { skipped: 0 } });
      everOpen = true;
    });
    mine.addEventListener("message", (e) => {
      if (me === current) router.deliver(String(e.data));
    });
    mine.addEventListener("close", () => {
      if (me !== current) return;
      queue = [];
      setStatus("closed");
      if (opened || ++failedOpens < REFUSED_AFTER) {
        retry();
        return;
      }
      void serverUp().then((up) => {
        if (me !== current) return;
        if (up) setStatus("refused");
        else retry();
      });
    });
  };

  const restart = () => {
    if (status === "refused") return;
    if (timer !== null) clearTimeout(timer);
    timer = null;
    delay = RECONNECT_INITIAL_MS;
    failedOpens = 0;
    const dropped = socket;
    current++;
    dropped?.close?.();
    // Calls sent on the dropped socket get no reply: they fail now.
    queue = [];
    setStatus("closed");
    open();
  };

  open();
  return Object.assign(router, { restart });
}

function connectWebSocket(): Transport {
  const query = new URLSearchParams(location.search);
  const token = query.get("token") ?? "";
  const scheme = location.protocol === "https:" ? "wss" : "ws";
  const serverUp = () =>
    fetch(`${location.origin}/`, { method: "HEAD", cache: "no-store" }).then(
      () => true,
      () => false,
    );
  // e2e only: a daemon with `--fake-ssh` bridges `/ws/ssh/<id>` to a fake
  // remote core. A failure closes the socket with its reason.
  const id = query.get("remote");
  if (id) {
    const machine = { id, name: query.get("name") ?? id };
    const link = new LinkState();
    const url = `${scheme}://${location.host}/ws/ssh/${encodeURIComponent(id)}?token=${encodeURIComponent(token)}`;
    const openSocket = () => {
      const socket = new WebSocket(url);
      // Open once the machine answers: the bridge accepts the socket before
      // it knows whether the machine's core starts.
      socket.addEventListener("message", () => link.set({ state: "open", reason: null, details: null }), {
        once: true,
      });
      socket.addEventListener("close", (e) =>
        link.set({ state: "failed", reason: e.reason || "exited", details: null }),
      );
      return socket;
    };
    const remote: RemoteWindow = {
      machine,
      onLink: (listener) => link.on(listener),
      reconnect() {},
      disconnect() {},
      stop() {},
    };
    return Object.assign(connectSocket(openSocket, serverUp), { remote });
  }
  const url = `${scheme}://${location.host}/ws?token=${encodeURIComponent(token)}`;
  return Object.assign(
    connectSocket(() => new WebSocket(url), serverUp),
    {
      openRemote: async (machine: RemoteMachine) => {
        const page = `/?token=${encodeURIComponent(token)}&remote=${encodeURIComponent(machine.id)}&name=${encodeURIComponent(machine.name)}`;
        window.open(page, `ssh-${machine.id}`);
      },
    },
  );
}

export function connect(): Transport {
  return inTauri() ? connectTauri() : connectWebSocket();
}
