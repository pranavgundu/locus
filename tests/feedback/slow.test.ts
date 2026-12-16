import { describe, expect, test } from "bun:test";
import { SLOW_AFTER_MS, nextTick, slowStatus } from "../../src/engine/slow";

const work = (since: number) => ({ busy: true, since, stopped: false });

describe("slowStatus", () => {
  test("stays quiet until the threshold", () => {
    expect(slowStatus(work(0), SLOW_AFTER_MS - 1, "2d").phase).toBe("idle");
    expect(slowStatus(work(0), SLOW_AFTER_MS, "2d").phase).toBe("slow");
  });
  test("counts whole seconds and changes its advice for a long wait", () => {
    const short = slowStatus(work(1000), 1000 + 2600, "2d");
    const long = slowStatus(work(1000), 1000 + 9100, "2d");
    expect(short).toMatchObject({ phase: "slow", seconds: 2 });
    expect(long).toMatchObject({ phase: "slow", seconds: 9 });
    expect((short as { hint: string }).hint).not.toBe((long as { hint: string }).hint);
  });
  test("3D advice talks about the view and the surface", () => {
    expect((slowStatus(work(0), 3000, "3d") as { hint: string }).hint).toMatch(/surface/);
  });
  test("idle when nothing is running, whatever the old start time", () => {
    expect(slowStatus({ busy: false, since: 0, stopped: false }, 99999, "2d").phase).toBe("idle");
    expect(slowStatus({ busy: true, since: null, stopped: false }, 99999, "2d").phase).toBe("idle");
  });
  test("after Stop it says the last picture is shown, until work starts again", () => {
    expect(slowStatus({ busy: false, since: null, stopped: true }, 0, "2d").phase).toBe("stopped");
    expect(slowStatus({ busy: true, since: 0, stopped: true }, 10, "2d").phase).toBe("idle");
  });
});

describe("nextTick", () => {
  test("first the threshold, then each whole second", () => {
    expect(nextTick(work(0), 400)).toBe(SLOW_AFTER_MS - 400);
    expect(nextTick(work(0), 2250)).toBe(750);
    expect(nextTick({ busy: false, since: null, stopped: false }, 0)).toBeNull();
  });
});
