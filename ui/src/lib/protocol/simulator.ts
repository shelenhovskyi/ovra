// Mirrors crates/core/src/protocol/simulator.rs.

/** A simulator's UDID. */
export type DeviceId = string;

export type SimDevice = {
  id: DeviceId;
  /** "iPhone 16 Pro". */
  name: string;
  /** "iOS 18.2". */
  runtime: string;
  booted: boolean;
};

export type SimulatorStatus = {
  /** `xcrun simctl` works: a Mac with Xcode's iOS platform. */
  available: boolean;
  /** AXe is installed, so the screen takes taps and typing. */
  touch: boolean;
  devices: SimDevice[];
  /** The project looks like a mobile app. */
  mobile: boolean;
  /** The simulators the project's agents may use. */
  shared: DeviceId[];
  /** Xcode has its MCP server for agents (`xcrun mcpbridge`). */
  xcode_tools: boolean;
  /** The project's agents get Xcode's tools. */
  xcode_tools_on: boolean;
  /** The running simulators the project's tab (no session) or its sessions used, the latest first. */
  uses: SimUse[];
  /** Running simulators another project holds. */
  elsewhere: SimHeld[];
};

export type SimUse = { device: DeviceId; session?: string };
export type SimHeld = { device: DeviceId; project: string };

/**
 * A frame for the Simulator tab: `image` is base64 of `mime`, `width` and `height` are pixels. `seq` counts a stream's
 * frames; 0 means a screenshot without a stream, so the tab asks again after a pause.
 */
export type SimFrame = {
  image: string;
  mime: "image/png" | "image/jpeg";
  width: number;
  height: number;
  seq: number;
};

/** Positions are ten-thousandths of the screen's width and height. */
export const SCREEN_SPAN = 10_000;

export type SimInput =
  | { kind: "tap"; x: number; y: number }
  | {
      kind: "swipe";
      from_x: number;
      from_y: number;
      to_x: number;
      to_y: number;
    }
  | { kind: "text"; text: string }
  /** `times` is 1 to 50, 1 when left out. */
  | { kind: "key"; key: SimKey; times?: number }
  | { kind: "home" }
  /** One step of a finger held on the screen: down, move (the screen follows at once), up. */
  | { kind: "touch"; phase: TouchPhase; x: number; y: number };

export type TouchPhase = "down" | "move" | "up";

/** Hardware keys for editing and moving around a form. */
export type SimKey =
  | "return"
  | "backspace"
  | "delete"
  | "tab"
  | "escape"
  | "left"
  | "right"
  | "up"
  | "down"
  | "select_all";

export type SimulatorRequest =
  | { method: "simulator.status"; params: { project?: string } }
  /** With `project`, that project's agents may use it from then on. */
  | { method: "simulator.boot"; params: { device: DeviceId; project?: string } }
  | { method: "simulator.shutdown"; params: { device: DeviceId } }
  /** A frame newer than `after` as soon as it comes, else the latest again after a short wait. */
  | { method: "simulator.frame"; params: { device: DeviceId; after?: number } }
  /** Shows it in Xcode's Simulator window too. */
  | { method: "simulator.window"; params: { device: DeviceId } }
  /** Installs AXe with the person's Homebrew; answers ok once it works. */
  | { method: "simulator.install_axe"; params: Record<string, never> }
  | { method: "simulator.input"; params: { device: DeviceId; input: SimInput } }
  /** Adds `xcode` (xcrun mcpbridge) to the project's .mcp.json if missing and turns it on, or off. */
  | {
      method: "simulator.use_xcode_tools";
      params: { project: string; on: boolean };
    }
  /** `seconds` back, 3600 when left out. */
  | {
      method: "simulator.crashes";
      params: { device: DeviceId; seconds?: number };
    }
  | { method: "simulator.saved"; params: { device: DeviceId } }
  | { method: "simulator.restore"; params: { device: DeviceId; bundle: string; id: string } };

/** A copy of an app's data Ovra made before agents drove it. */
export type SavedAppData = {
  id: string;
  bundle: string;
  taken_ms: number;
  /** Made of what a restore replaced. */
  before_restore: boolean;
};

/** A crash report of an app on the simulator, cut down. */
export type SimCrash = {
  /** The report's file name. */
  id: string;
  time: string;
  app: string;
  bundle?: string | null;
  exception: string;
  reason?: string | null;
  frames: string[];
};

export type SimulatorResponse =
  | { type: "simulator.status"; data: SimulatorStatus }
  | { type: "simulator.frame"; data: SimFrame }
  | { type: "simulator.crashes"; data: { crashes: SimCrash[] } }
  | { type: "simulator.saved"; data: { copies: SavedAppData[] } };

export type SimulatorResponseFor<M extends SimulatorRequest["method"]> = M extends "simulator.status"
  ? Extract<SimulatorResponse, { type: "simulator.status" }>
  : M extends "simulator.frame"
    ? Extract<SimulatorResponse, { type: "simulator.frame" }>
    : M extends "simulator.crashes"
      ? Extract<SimulatorResponse, { type: "simulator.crashes" }>
      : M extends "simulator.saved"
        ? Extract<SimulatorResponse, { type: "simulator.saved" }>
        : { type: "ok" };
