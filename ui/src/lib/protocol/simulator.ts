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
};

/** A screenshot: `png` is base64, `width` and `height` are pixels. */
export type SimScreen = { png: string; width: number; height: number };

/** Positions are ten-thousandths of the screen's width and height. */
export const SCREEN_SPAN = 10_000;

export type SimInput =
  | { kind: "tap"; x: number; y: number }
  | { kind: "swipe"; from_x: number; from_y: number; to_x: number; to_y: number }
  | { kind: "text"; text: string }
  | { kind: "home" };

export type SimulatorRequest =
  | { method: "simulator.status"; params: { project?: string } }
  /** With `project`, that project's agents may use it from then on. */
  | { method: "simulator.boot"; params: { device: DeviceId; project?: string } }
  | { method: "simulator.shutdown"; params: { device: DeviceId } }
  | { method: "simulator.screen"; params: { device: DeviceId } }
  /** Shows it in Xcode's Simulator window too. */
  | { method: "simulator.window"; params: { device: DeviceId } }
  | { method: "simulator.input"; params: { device: DeviceId; input: SimInput } };

export type SimulatorResponse =
  | { type: "simulator.status"; data: SimulatorStatus }
  | { type: "simulator.screen"; data: SimScreen };

export type SimulatorResponseFor<M extends SimulatorRequest["method"]> = M extends "simulator.status"
  ? Extract<SimulatorResponse, { type: "simulator.status" }>
  : M extends "simulator.screen"
    ? Extract<SimulatorResponse, { type: "simulator.screen" }>
    : { type: "ok" };
