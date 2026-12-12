import { expect, test } from "bun:test";
import { exposedStrips, integerShift, planGrid, preservedRect, sameKey } from "../src/graph/gridCache";

test("keys compare element-wise by identity", () => {
  const s = {};
  expect(sameKey([1, s, "a"], [1, s, "a"])).toBe(true);
  expect(sameKey([1, s], [1, {}])).toBe(false);
  expect(sameKey([1], [1, 2])).toBe(false);
  expect(sameKey(null, [1])).toBe(false);
  expect(sameKey([NaN], [NaN])).toBe(true);
});

test("a pan is reusable only when it is a whole number of device pixels", () => {
  // 50 px per unit: moving the centre 0.2 units left moves content 10 px right; y flips.
  expect(integerShift({ cx: 0, cy: 0 }, { cx: -0.2, cy: 0.1 }, 50, 50, 2)).toEqual({ dx: 10, dy: 5 });
  expect(integerShift({ cx: 0, cy: 0 }, { cx: 0, cy: 0 }, 50, 50, 1)).toEqual({ dx: 0, dy: 0 });
  expect(integerShift({ cx: 0, cy: 0 }, { cx: 0.01, cy: 0 }, 50, 50, 1)).toBeNull();
  expect(integerShift({ cx: 0, cy: 0 }, { cx: 0.02, cy: 0 }, 50, 50, 1.5)).toBeNull();
  expect(integerShift({ cx: 0, cy: 0 }, { cx: NaN, cy: 0 }, 50, 50, 1)).toBeNull();
});

test("exposed strips are the sides the shifted bitmap leaves empty", () => {
  expect(exposedStrips(10, 0, 100, 80)).toEqual([{ x: 0, y: 0, w: 10, h: 80 }]);
  expect(exposedStrips(-10, 5, 100, 80)).toEqual([{ x: 90, y: 0, w: 10, h: 80 }, { x: 0, y: 0, w: 100, h: 5 }]);
  expect(exposedStrips(0, -7, 100, 80)).toEqual([{ x: 0, y: 73, w: 100, h: 7 }]);
  expect(exposedStrips(0, 0, 100, 80)).toEqual([]);
});

test("the preserved rect shrinks by the margin and vanishes when nothing is left", () => {
  expect(preservedRect(10, -4, 100, 80, 20)).toEqual({ x: 30, y: 20, w: 50, h: 36 });
  expect(preservedRect(0, 0, 100, 80, 40)).toBeNull();
});

const base = { prevKey: [1, "a"], key: [1, "a"], prev: { cx: 0, cy: 0 }, next: { cx: 0, cy: 0 }, sx: 50, sy: 50, width: 400, height: 300, dpr: 1, rigid: true, margin: () => 40 };

test("plans: skip, shift with edge redraws, and every reason to redraw in full", () => {
  expect(planGrid(base).kind).toBe("skip");
  const plan = planGrid({ ...base, next: { cx: -0.2, cy: 0 } });
  expect(plan.kind).toBe("shift");
  if (plan.kind === "shift") {
    expect([plan.dx, plan.dy]).toEqual([10, 0]);
    expect(plan.redraw).toContainEqual({ x: 0, y: 0, w: 50, h: 300 }); // strip 10 + margin 40
    expect(plan.redraw).toContainEqual({ x: 360, y: 0, w: 40, h: 300 }); // right band
  }
  expect(planGrid({ ...base, key: [2, "a"], next: { cx: -0.2, cy: 0 } }).kind).toBe("full");
  expect(planGrid({ ...base, next: { cx: -0.21, cy: 0 } }).kind).toBe("full");
  expect(planGrid({ ...base, rigid: false, next: { cx: -0.2, cy: 0 } }).kind).toBe("full");
  expect(planGrid({ ...base, prev: null }).kind).toBe("full");
  expect(planGrid({ ...base, margin: () => 140, next: { cx: -0.2, cy: 0 } }).kind).toBe("full");
});

import { GridTracker, nearRoundingTie, type GridPlanInput } from "../src/graph/gridCache";
const panBase = { sx: 50, sy: 50, width: 400, height: 300, dpr: 1, rigid: true, margin: () => 20 };
const frame = (cx: number, extra: Partial<Parameters<GridTracker["decide"]>[0]> = {}) =>
  ({ ...panBase, key: ["k"], next: { cx, cy: 0 }, ...extra }) as Omit<GridPlanInput, "prevKey" | "prev"> & { force?: boolean };

test("float noise around a .5 rounding tie forces a full redraw instead of a shift", () => {
  expect(nearRoundingTie(10.5 + 1e-9)).toBe(true);
  expect(nearRoundingTie(10.4)).toBe(false);
  const t = new GridTracker();
  t.decide(frame(0)); t.commit(["k"], 0, 0, true);
  expect(t.decide(frame(-0.2)).plan.kind).toBe("shift");
  const tied = new GridTracker();
  tied.decide(frame(0)); tied.commit(["k"], 0, 0, true);
  expect(tied.decide(frame(-0.2, { hasTie: () => true })).plan.kind).toBe("full");
});

test("a pan sequence: full, shifts that arm the settle timer, skips that leave it alone", () => {
  const t = new GridTracker();
  const step = (cx: number, extra: { key?: string[]; force?: boolean } = {}) => {
    const d = t.decide(frame(cx, extra));
    if (d.plan.kind !== "skip") t.commit(extra.key ?? ["k"], cx, 0, true);
    return d;
  };
  expect(step(0)).toMatchObject({ plan: { kind: "full" }, timer: "clear" });
  expect(step(-0.2)).toMatchObject({ plan: { kind: "shift", dx: 10 }, timer: "arm" });
  expect(step(-0.4)).toMatchObject({ plan: { kind: "shift", dx: 10 }, timer: "arm" });
  // A scene result lands at the same centre: nothing is drawn and the pending settle redraw survives.
  expect(step(-0.4)).toMatchObject({ plan: { kind: "skip" }, timer: "keep" });
  // Fractional pan or a different key: full draw, which cancels the timer.
  expect(step(-0.405)).toMatchObject({ plan: { kind: "full" }, timer: "clear" });
  expect(step(-0.605, { key: ["other"] })).toMatchObject({ plan: { kind: "full" }, timer: "clear" });
  // The settle redraw is forced and full; the next identical frame can then be skipped.
  expect(step(-0.605, { key: ["other"], force: true })).toMatchObject({ plan: { kind: "full" }, timer: "clear" });
  expect(step(-0.605, { key: ["other"] })).toMatchObject({ plan: { kind: "skip" }, timer: "keep" });
});

test("a draw that never committed leaves no cache to shift from", () => {
  const t = new GridTracker();
  t.decide(frame(0)); t.commit(["k"], 0, 0, true);
  t.decide(frame(-0.2)); // drew, but threw before commit
  expect(t.decide(frame(-0.4)).plan.kind).toBe("full");
});
