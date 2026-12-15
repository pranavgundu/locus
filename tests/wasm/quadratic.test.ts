import { expect, test } from "bun:test";
import { call } from "./engine";
import { prepareStrokes } from "../../src/graph/strokes";

test("bounded oscillations still finish without the horizontal-width shortcut", () => {
  for (const span of [100, 1000, 100000]) {
    const result = call({ operation: "scene", document: { expressions: [{ id: "s", source: "y=10sin(x)" }] },
      viewport: { x_min: -span, x_max: span, y_min: -span, y_max: span } });
    const row = result.rows[0];
    expect(row.error).toBeNull();
    expect(row.graph.quality).toBe("complete");
    expect(row.graph.segments).toHaveLength(1);
  }
});

test("high-density quadratics keep their vertex and both visible branches at wide zoom", () => {
  for (const samples of [6000, 10000]) for (const span of [10, 1e6, 1e8, 5e8, 1e12]) for (const shift of [0, span / 10000]) {
    const bounds = { x_min: -span, x_max: span, y_min: -span, y_max: span };
    const result = call({ operation: "scene",
      document: { expressions: [{ id: "q", source: `y=(x-${shift})^2` }] },
      viewport: bounds, options: { samples, discontinuity_threshold: 8, contour_resolution: 32 },
    });
    const row = result.rows[0], label = `span=${span}, samples=${samples}, shift=${shift}`;
    expect(row.error, label).toBeNull();
    expect(row.graph.quality, label).toBe("complete");
    const points = row.graph.segments.flat();
    expect(points.some((p: any) => p.y < span * 0.0002), label).toBe(true);
    const rendered = prepareStrokes(row.graph.segments, bounds, 1000 / span, 1000 / span).flat();
    expect(rendered.some(p => p.y < span * 0.0002), label).toBe(true);
    expect(rendered.some(p => p.x < shift && p.y > span * 0.9), label).toBe(true);
    expect(rendered.some(p => p.x > shift && p.y > span * 0.9), label).toBe(true);
    expect(rendered.length, label).toBeLessThan(200);
  }
});
