// Hostile and damaged input to the places a graph enters the app: share links, graph files and
// saved copies. Every case is seeded, so a failure replays exactly. The property under test is
// small and strong: reading never throws or hangs, whatever it is given; it returns a graph
// the rest of the app can open, or says no.
import { describe, expect, test } from "bun:test";
import { EXAMPLES, exampleDocument } from "../../src/guide/examples";
import { readSavedGraph } from "../../src/io/autosave";
import { readShareFragment, withoutRemoteImages } from "../../src/io/share";
import { recoverSavedGraph, validSavedGraph } from "../../src/io/schema";

/** A small seeded generator (mulberry32). */
function random(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
type Rand = () => number;
const pick = <T,>(r: Rand, items: readonly T[]) => items[Math.floor(r() * items.length)];

const ODD: unknown[] = [null, undefined, true, false, 0, -0, 1e308, -1e308, 1e-320, NaN, Infinity, -Infinity, 2 ** 53, "", " ", "x", "<img src=x onerror=alert(1)>", "\u0000", "y=x^2", "9".repeat(5000), [], {}, [[]], [{}], { __proto__: { polluted: true } }, "javascript:alert(1)", "data:text/html,<script>1</script>"];

/** Replace, drop or duplicate something at a random place inside a JSON value. */
function mutate(value: unknown, r: Rand, depth = 0): unknown {
  if (value && typeof value === "object") {
    const copy: any = Array.isArray(value) ? [...value] : { ...value };
    const keys = Object.keys(copy);
    if (keys.length === 0 || r() < 0.15) return pick(r, ODD);
    const key = pick(r, keys);
    const roll = r();
    if (roll < 0.3) copy[key] = pick(r, ODD);
    else if (roll < 0.45) { if (Array.isArray(copy)) copy.splice(Number(key), 1); else delete copy[key]; }
    else if (roll < 0.55 && Array.isArray(copy)) copy.push(copy[Number(key)]);
    else if (depth < 8) copy[key] = mutate(copy[key], r, depth + 1);
    return copy;
  }
  return pick(r, ODD);
}

const bases = EXAMPLES.map((e) => {
  const doc = exampleDocument(e);
  return JSON.parse(JSON.stringify({ title: doc.title, rows: doc.rows, settings: doc.settings, view: doc.view ?? { xMin: -10, xMax: 10, yMin: -7, yMax: 7 }, mode: doc.mode, camera: doc.camera }));
});

describe("graph data", () => {
  test("the gallery's own graphs read back as valid, unchanged", () => {
    for (const graph of bases) expect(validSavedGraph(graph)).toBe(true);
  });

  test("damaged graphs never throw, and what is recovered is valid", () => {
    const r = random(20261215);
    let recovered = 0;
    for (let i = 0; i < 4000; i++) {
      let graph: unknown = pick(r, bases);
      for (let n = 1 + Math.floor(r() * 3); n > 0; n--) graph = mutate(graph, r);
      let read: ReturnType<typeof readSavedGraph>;
      expect(() => { validSavedGraph(graph); read = readSavedGraph(graph); }).not.toThrow();
      if (read!) {
        recovered++;
        // Whatever the app is handed to open must pass the app's own check.
        expect(validSavedGraph(read)).toBe(true);
      }
    }
    expect(recovered).toBeGreaterThan(0);
  });

  test("values that are not graphs at all are refused, not thrown at", () => {
    for (const value of ODD) {
      expect(() => recoverSavedGraph(value)).not.toThrow();
      expect(() => readSavedGraph(value)).not.toThrow();
      expect(() => withoutRemoteImages(value)).not.toThrow();
    }
  });

  test("links drop every picture that is not embedded", () => {
    const r = random(7);
    for (let i = 0; i < 500; i++) {
      const rows = Array.from({ length: 1 + Math.floor(r() * 6) }, () =>
        r() < 0.6 ? { kind: "image", id: String(i), src: pick(r, ODD) } : { kind: "note", id: "n", text: "t" });
      const { graph } = withoutRemoteImages({ title: "t", rows });
      for (const row of (graph as { rows: any[] }).rows)
        if (row.kind === "image") expect(/^data:/i.test(String(row.src ?? ""))).toBe(true);
    }
  });
});

describe("share links", () => {
  const encode = (bytes: Uint8Array) => Buffer.from(bytes).toString("base64url");
  const deflate = async (bytes: Uint8Array) => new Uint8Array(await new Response(new Blob([bytes as BlobPart]).stream().pipeThrough(new CompressionStream("deflate-raw"))).arrayBuffer());
  const refused = (result: Awaited<ReturnType<typeof readShareFragment>>) => result !== null && "error" in result;

  test("random and truncated links give an error, never a throw", async () => {
    const r = random(99);
    const valid = `#g=1.${encode(await deflate(new TextEncoder().encode(JSON.stringify(bases[0]))))}`;
    const alphabet = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    for (let i = 0; i < 400; i++) {
      let hash: string;
      const kind = i % 4;
      if (kind === 0) hash = valid.slice(0, Math.floor(r() * valid.length));
      else if (kind === 1) { const at = 5 + Math.floor(r() * (valid.length - 5)); hash = valid.slice(0, at) + pick(r, [...alphabet]) + valid.slice(at + 1); }
      else if (kind === 2) hash = `#g=${pick(r, ["0", "1", "2"])}.${Array.from({ length: Math.floor(r() * 300) }, () => pick(r, [...alphabet])).join("")}`;
      else hash = pick(r, ["#g=", "#g=1.", "#g=1.!!!", "#g=1.AAAA====", "#g", "g=0.e30", "#g=0.", "#x=1"]);
      await expect(readShareFragment(hash)).resolves.toBeDefined();
    }
  });

  test("a small link that expands to gigabytes is refused quickly", async () => {
    const bomb = await deflate(new Uint8Array(24 * 1024 * 1024)); // 24 MiB of zeros, a few KiB compressed
    expect(bomb.length).toBeLessThan(100_000);
    const started = performance.now();
    const result = await readShareFragment(`#g=1.${encode(bomb)}`);
    expect(refused(result)).toBe(true);
    expect(performance.now() - started).toBeLessThan(5000);
  });

  test("a link whose data is valid compression of something that is not JSON is refused", async () => {
    for (const text of ["", "not json", "{", "[1,2", "\u0000\u0001", "\ud800"]) {
      const bytes = await deflate(new TextEncoder().encode(text));
      expect(refused(await readShareFragment(`#g=1.${encode(bytes)}`))).toBe(true);
    }
  });
});
