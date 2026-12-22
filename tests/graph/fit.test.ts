import { expect, test } from "bun:test";
import { fitPoints, fitView } from "../../src/graph/fit";
import type { SceneResult } from "../../src/engine/scene";
import type { GraphOutput, Value } from "../../src/lib/types";
import type { Row } from "../../src/state/model";

const none = { x: false, y: false };
const scene = (rows: Record<string, { value?: unknown; graph?: Partial<GraphOutput>; hidden?: boolean; owner?: string }>): SceneResult => ({
  mode: "2d", seq: 1, bounds: { x_min: -1, x_max: 1, y_min: -1, y_max: 1 },
  rows: new Map(Object.entries(rows).map(([id, r]) => [id, { id, error: null, missing: [], value: (r.value ?? null) as Value | null,
    graph: { id, segments: [], contours: [], styled_contours: [], points: [], inequality_mesh: [], polygon_mesh: [], polygons: [], connected_paths: [], boundary_style: null, data_plot: null, ...r.graph } }])),
  doc: { expressions: [], shades: [], colors: {}, regressions: {}, styles: new Map(Object.entries(rows).map(([id, r]) => [id, { owner: r.owner ?? id, color: "#000000", hidden: !!r.hidden, lineStyle: "solid", lineWidth: 2, opacity: 1 }])) } as unknown as SceneResult["doc"],
});
const point = (x: number, y: number) => ({ type: "point", value: [x, y] });

test("data outside the view counts, though none of it is drawn", () => {
  const s = scene({ "t#p1": { owner: "t", value: { type: "list", value: [point(1, 52), point(3, 85)] } }, p: { value: point(900, 900) } });
  expect(fitPoints(s, [{ id: "t", kind: "table", columns: [] }] as Row[], none)).toEqual([{ x: 1, y: 52 }, { x: 3, y: 85 }]);
  expect(fitPoints(s, [], none)).toHaveLength(3);
});
test("statistical plots are framed whole; hidden rows and curves are not", () => {
  const s = scene({
    h: { graph: { data_plot: { kind: "histogram", geometry: { bars: [{ lower: 99, upper: 100, height: 4 }] } } as never } },
    b: { graph: { data_plot: { kind: "box_plot", geometry: { box_plot: { y: 2, box_height: 1, lower_fence: 90, upper_fence: 110, q1: 95, q3: 105, median: 100, outliers: [130] } } } as never } },
    gone: { hidden: true, value: point(1e6, 1e6) }, c: { graph: { segments: [[{ x: 0, y: 0 }, { x: 1e5, y: 1 }]] } },
  });
  const view = fitView(fitPoints(s, [], none), 800, 600, false)!;
  expect([view.xMin, view.xMax, view.yMin, view.yMax]).toEqual([86, 134, -0.4, 4.4]);
  expect(fitView(fitPoints(scene({ c: { graph: { segments: [[{ x: 0, y: 0 }, { x: 1, y: 1 }]] } } }), [], none), 800, 600, true)).toBeNull();
});
test("a log axis fits in its own coordinates and skips what it cannot show", () => {
  const s = scene({ l: { value: { type: "list", value: [point(1, 5), point(1000, 6), point(-4, 7)] } } });
  expect(fitPoints(s, [], { x: true, y: false }).map((p) => p.x).map(Math.round)).toEqual([0, 3]);
});
