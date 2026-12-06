// Mirrors crates/core/src/protocol/browser.rs: the agent browser.

import type { SessionId } from "./agents";
import type { AllowedHost } from "./netproxy";

export type PageId = string;

/** `conditions`: what the agent made the page believe, such as "Slow 3G". */
export type PageInfo = { id: PageId; session: SessionId; url: string; title: string; conditions?: string[] };

/** CSS pixels of the page's viewport, rounded. */
export type Rect = { x: number; y: number; width: number; height: number };

export type MouseButton = "left" | "middle" | "right";

/**
 * The person's input for a page they took over. `modifiers` is a bit set:
 * Alt 1, Ctrl 2, Meta 4, Shift 8.
 */
export type InputEvent =
  | { kind: "mouse_move"; x: number; y: number; modifiers?: number }
  | { kind: "mouse_down"; x: number; y: number; button: MouseButton; clicks: number; modifiers?: number }
  | { kind: "mouse_up"; x: number; y: number; button: MouseButton; clicks: number; modifiers?: number }
  | { kind: "wheel"; x: number; y: number; delta_x: number; delta_y: number; modifiers?: number }
  | { kind: "key_down"; key: string; code: string; text?: string | null; modifiers?: number }
  | { kind: "key_up"; key: string; code: string; modifiers?: number };

/** Read from what the page's build exposes; always a guess. */
export type SourceGuess = { component: string | null; file: string | null; line: number | null };

/** An element the person picked, as the agent gets it. */
export type Pick = {
  pick_id: string;
  url: string;
  selector: string;
  /** A role-and-name locator, e.g. `button "Save"`. */
  locator: string;
  tag: string;
  id?: string | null;
  classes?: string[];
  attributes?: Record<string, string>;
  /** The first 200 characters of its text. */
  text: string;
  /** `outerHTML`, cut to 2 KiB. */
  html: string;
  rect: Rect;
  styles?: Record<string, string>;
  source?: SourceGuess | null;
  note?: string;
};

/** What a screencast frame shows, to map the canvas onto the page. */
export type FrameMetadata = { width: number; height: number; scroll_x: number; scroll_y: number };

/** Why a session's agent browser cannot run. */
export type BrowserRefusal = "no_chromium" | "no_sandbox" | "not_supported" | "not_sandboxed" | "session_ended";

export type BrowserAvailability =
  | { state: "available" }
  /** `reason` is the core's words, with the detail the code lacks. */
  | { state: "refused"; code: BrowserRefusal; reason: string };

export type BrowserRequest =
  /** Whether the session's browser can run, without starting it. */
  | { method: "browser.status"; params: { session: SessionId } }
  | {
      method: "browser.open";
      params: { session: SessionId; url: string; width?: number | null; height?: number | null };
    }
  | { method: "browser.close"; params: { page: PageId } }
  /** Frames flow only while a panel shows the page. */
  | { method: "browser.screencast"; params: { page: PageId; on: boolean } }
  | { method: "browser.input"; params: { page: PageId; event: InputEvent } }
  /** The element at a point, or its ancestor `up` levels above. */
  | { method: "browser.pick"; params: { page: PageId; x: number; y: number; up?: number } }
  /** The picks of a message the person sends, with their notes. */
  | { method: "browser.attach"; params: { page: PageId; picks: Pick[] } }
  /** `script`: the answer is about running a script on a page the person typed into. */
  | { method: "browser.answer_navigation"; params: { page: PageId; origin: string; allow: boolean; script?: boolean } }
  /** The person allows a site for the session's agent browser alone: it loads without asking, its commands never reach it. */
  | { method: "browser.allow_site"; params: { session: SessionId; site: AllowedHost } }
  /** The last few screenshots the session's agent took, oldest first, without images. */
  | { method: "browser.shots"; params: { session: SessionId } }
  | { method: "browser.shot"; params: { session: SessionId; id: number } }
  /** The recordings the session's agent made with `browser_record`, the last few, oldest first, without frames. */
  | { method: "browser.recordings"; params: { session: SessionId } }
  | { method: "browser.recording"; params: { session: SessionId; id: number } }
  /** The errors and warnings a page logged after line `since`, the latest 50. */
  | { method: "browser.console"; params: { page: PageId; since?: number } };

/** A screenshot an agent took of a page of its browser; `url` and `title` come from the page. */
export interface ShotInfo {
  id: number;
  url: string;
  title: string;
}

/** A recording an agent made of a page; `url` and `title` come from the page, `ms` is how long it ran. */
export interface RecordingInfo {
  id: number;
  url: string;
  title: string;
  frames: number;
  ms: number;
}

/** One frame of a recording: `ms` from its start, `jpeg` base64. */
export interface RecordedFrame {
  ms: number;
  jpeg: string;
}

/** A line a page logged; `text` comes from the page. */
export interface ConsoleLine {
  n: number;
  level: "error" | "warning";
  text: string;
  /** Where it was logged or thrown, innermost first. */
  stack?: StackFrame[];
}

/** One call of a logged stack; lines and columns from 1. */
export interface StackFrame {
  function: string;
  url: string;
  line: number;
  column: number;
  /** The original file by the script's source map; `path` relative where it looks like the project's. */
  source?: { path: string; line: number; column: number };
}

export type BrowserResponse =
  | { type: "browser.page"; data: PageInfo }
  | { type: "browser.picked"; data: Pick }
  | { type: "browser.status"; data: BrowserAvailability }
  | { type: "browser.shots"; data: ShotInfo[] }
  /** `png` is base64. */
  | { type: "browser.shot"; data: { png: string } }
  | { type: "browser.recordings"; data: RecordingInfo[] }
  | { type: "browser.recording"; data: { frames: RecordedFrame[] } }
  | { type: "browser.console"; data: { lines: ConsoleLine[] } };

export type BrowserEvent =
  /** `jpeg` is base64. */
  | { type: "browser.frame"; data: { page: PageId; jpeg: string; metadata: FrameMetadata } }
  | { type: "browser.pages"; data: { session: SessionId; pages: PageInfo[] } }
  /** `script`: the agent wants to run a script on a page the person typed into, not to open it. */
  | {
      type: "browser.navigation_asked";
      data: { page: PageId; session: SessionId; origin: string; script?: boolean };
    }
  /** An agent is about to act on a page: `caption` names the step, `at` where it lands, when known. */
  | { type: "browser.acting"; data: Acting };

/** A point in CSS pixels of the page's viewport. */
export type Spot = { x: number; y: number };

/** What the person watching sees of an agent's step: "Clicks Sign in", and where. */
export type Acting = { page: PageId; session: SessionId; caption: string; at?: Spot };

/** The response type of each `browser.*` method. */
export type BrowserResponseFor<M extends BrowserRequest["method"]> = M extends "browser.open"
  ? Extract<BrowserResponse, { type: "browser.page" }>
  : M extends "browser.pick"
    ? Extract<BrowserResponse, { type: "browser.picked" }>
    : M extends "browser.status"
      ? Extract<BrowserResponse, { type: "browser.status" }>
      : M extends "browser.shots"
        ? Extract<BrowserResponse, { type: "browser.shots" }>
        : M extends "browser.shot"
          ? Extract<BrowserResponse, { type: "browser.shot" }>
          : M extends "browser.recordings"
            ? Extract<BrowserResponse, { type: "browser.recordings" }>
            : M extends "browser.recording"
              ? Extract<BrowserResponse, { type: "browser.recording" }>
              : M extends "browser.console"
                ? Extract<BrowserResponse, { type: "browser.console" }>
                : { type: "ok" };
