import { expect } from "bun:test";
import { buildDocument } from "../../src/engine/document";
import { type Row } from "../../src/state/model";
import type { SceneRow } from "../../src/lib/types";
import { checked as call } from "./engine";

export const sceneOf = (rows: Row[]) => {
  const doc = buildDocument(rows);
  const document = {
    expressions: doc.expressions, labels: doc.labels,
    hidden_graphs: [...doc.styles].filter(([, s]) => s.hidden).map(([id]) => id),
  };
  const viewport = { x_min: -10, x_max: 10, y_min: -10, y_max: 10 };
  const options = { samples: 81, contour_resolution: 16, discontinuity_threshold: 8 };
  // Both the one-shot scene and the split prepare → sample path the worker pool uses.
  const whole = call({ operation: "scene", latex: true, document, viewport, options });
  const prepared = call({ operation: "prepare_scene", latex: true, document });
  const sampled = call({ operation: "sample_scene", prepared, viewport, options });
  for (const s of [whole, sampled]) expect(s.rows.map((r: SceneRow) => r.labels ?? null)).toEqual(whole.rows.map((r: SceneRow) => r.labels ?? null));
  return new Map<string, SceneRow>(whole.rows.map((r: SceneRow) => [r.id, r]));
};
