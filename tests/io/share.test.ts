import { expect, test } from "bun:test";
import { useGraph } from "../../src/state/store";
import { expression, newImage } from "../../src/state/model";
import { openSharedHash, readShareFragment, shareFragment, MAX_LINK_CHARS } from "../../src/io/share";

const setGraph = (title: string, rows = [expression("y=x^2", "ink", { id: "a" }), expression("y=\\sin\\left(x\\right)", "prussian", { id: "b" })]) =>
  useGraph.setState({ title, rows, past: [], future: [] });

test("a graph survives a trip through a share link", async () => {
  setGraph("Shared parabola");
  const made = await shareFragment();
  if ("error" in made) throw new Error(made.error);
  expect(made.fragment).toMatch(/^g=1\.[A-Za-z0-9_-]+$/);
  // A link is plain URL text, and short for a small graph.
  expect(made.fragment.length).toBeLessThan(2000);
  setGraph("Something else", []);
  expect(await openSharedHash(`#${made.fragment}`)).toBe(true);
  const s = useGraph.getState();
  expect(s.title).toBe("Shared parabola");
  expect(s.rows.map((r) => r.id)).toEqual(["a", "b"]);
  expect(s.past).toEqual([]);
});

test("an address that is not a share link is left alone", async () => {
  expect(await openSharedHash("")).toBeNull();
  expect(await openSharedHash("#section")).toBeNull();
  expect(await readShareFragment("#other=1")).toBeNull();
});

test("damaged, wrong or hostile links are refused and leave the document alone", async () => {
  setGraph("Keep me");
  for (const hash of ["#g=", "#g=1.", "#g=1.!!!", "#g=2.abcd", "#g=1.AAAA", "#g=0.bm90IGpzb24", "#g=0.e30"]) {
    const result = await openSharedHash(hash);
    expect(typeof result === "string" || result === null).toBe(true);
    expect(result).not.toBe(true);
  }
  expect(useGraph.getState().title).toBe("Keep me");
});

test("a small link cannot inflate into a huge document", async () => {
  // 40 MB of zeros compresses to a few kilobytes of link.
  const stream = new CompressionStream("deflate-raw");
  const writer = stream.writable.getWriter();
  void writer.write(new Uint8Array(40 * 1024 * 1024)).then(() => writer.close());
  const bytes = new Uint8Array(await new Response(stream.readable).arrayBuffer());
  const text = btoa(String.fromCharCode(...bytes)).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  expect(text.length).toBeLessThan(MAX_LINK_CHARS * 2);
  const result = await readShareFragment(`#g=1.${text}`);
  expect(result).toEqual({ error: "That link is damaged or not a Locus graph." });
});

test("a graph too big for a link says to save it as a file", async () => {
  // Incompressible text, such as an embedded picture, makes the link too long.
  const noise = Array.from({ length: 60_000 }, () => Math.random().toString(36).slice(2, 4)).join("");
  setGraph("Big", [expression(`x=1`, "ink", { id: "n", label: noise } as never)]);
  const made = await shareFragment();
  expect("error" in made && made.error).toMatch(/Save it as a file/);
});

test("a share link drops pictures that point at the web", async () => {
  const gif = "data:image/gif;base64,R0lGODlhAQABAAAAACw=";
  const img = (id: string, src: string) => ({ ...newImage(src, "p", 1), id });
  const rows = [expression("y=x", "ink", { id: "a" }), img("r", "https://example.com/t.png"), img("d", gif)];
  const text = JSON.stringify({ title: "t", rows, view: { xMin: -1, xMax: 1, yMin: -1, yMax: 1 } });
  const fragment = `g=0.${btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "")}`;
  setGraph("Nothing here yet", []);
  expect(await openSharedHash(`#${fragment}`)).toBe("Pictures from the web were left out.");
  expect(useGraph.getState().rows.map(r => r.id)).toEqual(["a", "d"]);

  // Sharing leaves them out too, and says so.
  setGraph("Pics", rows as never);
  const made = await shareFragment();
  expect("fragment" in made && made.omitted).toBe(1);
  setGraph("Pics", [img("r", "https://example.com/t.png")] as never);
  expect("error" in (await shareFragment())).toBe(true);
});
