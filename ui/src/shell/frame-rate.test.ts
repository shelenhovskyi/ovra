import { describe, expect, it } from "vitest";
import { FrameMeter } from "./frame-rate";

describe("FrameMeter", () => {
  it("gives frames a second and the slowest frame once a second is full", () => {
    const meter = new FrameMeter();
    const readings = [];
    // 120 frames at 8.33 ms, one of them 33 ms.
    let now = 0;
    for (let i = 0; i <= 121; i++) {
      now += i === 50 ? 33 : 1000 / 120;
      const reading = meter.frame(now);
      if (reading) readings.push(reading);
    }
    expect(readings).toEqual([{ fps: 117, slowest: 33 }]);
  });

  it("starts each second afresh", () => {
    const meter = new FrameMeter();
    const readings = [];
    // A slow first second (one 200 ms freeze), then a smooth 60 Hz one.
    let now = 0;
    for (let i = 0; i < 300; i++) {
      now += i === 10 ? 200 : 1000 / 60;
      const reading = meter.frame(now);
      if (reading) readings.push(reading);
    }
    expect(readings.slice(0, 2)).toEqual([
      { fps: 49, slowest: 200 },
      { fps: 60, slowest: 17 },
    ]);
  });
});
