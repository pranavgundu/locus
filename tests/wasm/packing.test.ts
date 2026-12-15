import { expect, test } from "bun:test";
import init, { engine, SceneSession } from "../../src/wasm/locus_wasm.js";
import { attachGeometry } from "../../src/engine/backend/geometry";
import { pack, unpack } from "../../src/engine/backend/transfer";
import { compactSurfaces } from "../../src/engine/mesh";

/** The worker's buffer route must hand the UI exactly what the JSON route did. */
test("packed sampling rebuilds the same scene as JSON sampling for every geometry family", async () => {
  await init({ module_or_path: await Bun.file(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)).arrayBuffer() });
  const sources = [
    "y=sin(x)", "x^2+y^2=4", "sin(x)cos(y)>0.3", "0<y<sin(x)", "(cos(t),sin(3t))", "r=sin(5\\theta)",
    "P=[(1,2),(3,4),(5,-1)]", "polygon((0,0),(1,0),(0,1))", "y=\\tan(x)", "L=[1...300]", "(L/30,\\sin(L))",
  ];
  const cases: { document: unknown; viewport: number[] }[] = [
    { document: { expressions: sources.map((source, i) => ({ id: `r${i}`, source })) }, viewport: [-10, 10, -7, 7] },
    { document: { three_d: true, expressions: [{ id: "s", source: "z=sin(x)cos(y)" }, { id: "i", source: "x^2+y^2+z^2=9" },
      { id: "c", source: "(\\cos(t),\\sin(t),t/5)" }, { id: "p", source: "(1,2,3)" }] }, viewport: [-5, 5, -5, 5] },
  ];
  for (const { document, viewport } of cases) {
    const prepared = engine(JSON.stringify({ operation: "prepare_scene", latex: true, document }));
    const ids = JSON.parse(prepared).graphs.map((g: { id: string }) => g.id);
    const session = new SceneSession(prepared);
    const options = JSON.stringify({ samples: 1200, contour_resolution: 48, implicit_surface_resolution: 24, prefer_implicit_shader: false });
    const [x0, x1, y0, y1] = viewport;
    const viaJson = unpack(pack(compactSurfaces(JSON.parse(session.sample(JSON.stringify(ids), x0, x1, y0, y1, options)))));
    const packed = session.sample_packed(JSON.stringify(ids), x0, x1, y0, y1, options);
    const result = JSON.parse(packed.json());
    attachGeometry(result, JSON.parse(packed.layout()), packed.take_f64(), packed.take_f32(), []);
    packed.free();
    const viaBuffers = unpack(pack(compactSurfaces(result)));
    // Large point arrays unpack lazily behind getters, which bun's toEqual does not call; structuredClone reads them.
    expect(structuredClone(viaBuffers)).toEqual(structuredClone(viaJson));
    // The comparison covers real geometry, not empty rows.
    const graphs = (viaBuffers as { rows: { graph?: Record<string, any> }[] }).rows.map((r) => r.graph).filter(Boolean);
    const total = (key: string) => graphs.reduce((n, g) => n + (Array.isArray(g![key]) ? g![key].flat().length : 0), 0);
    if ((document as { three_d?: boolean }).three_d) {
      expect(graphs.filter((g) => g!.surface_mesh?.positions.length).length).toBe(2);
      expect(total("space_segments") + total("points3d")).toBeGreaterThan(0);
    } else {
      for (const key of ["segments", "contours", "inequality_mesh", "points", "styled_contours", "polygon_mesh"]) expect(total(key)).toBeGreaterThan(0);
    }
    session.free();
  }
}, 60000);
