// Mirrors crates/core/src/protocol/ondevice.rs.

/** What the computer can do by itself, without an agent or the network. */
export type OnDeviceState = {
  /** Whether it can turn speech into text by itself. */
  dictation: boolean;
  /** Whether it has a model of its own for small text jobs. */
  model: boolean;
  /** Whether that model names tasks (the person's switch, on by default). */
  names: boolean;
};

export type OnDeviceRequest =
  | { method: "ondevice.get" }
  | { method: "ondevice.set_names"; params: { on: boolean } }
  /** Answers `ok` once it listens; `ondevice.heard` and `ondevice.stopped` follow. */
  | { method: "ondevice.listen" }
  | { method: "ondevice.stop" };

export type OnDeviceResponse = { type: "ondevice.state"; data: OnDeviceState };

export type OnDeviceResponseFor<M extends OnDeviceRequest["method"]> = M extends "ondevice.listen" | "ondevice.stop"
  ? { type: "ok" }
  : OnDeviceResponse;

export type OnDeviceEvent =
  /** Everything heard since `ondevice.listen`; each replaces the one before. */
  | { type: "ondevice.heard"; data: { text: string } }
  /** Listening ended; `problem` says why when it could not go on. */
  | { type: "ondevice.stopped"; data: { problem?: string } };
