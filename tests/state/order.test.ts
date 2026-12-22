import { describe, expect, test } from "bun:test";
import { expression, type Row } from "../../src/state/model";
import { dropAt, placeInside, placeOutside, shiftRows, topRows } from "../../src/state/order";

const row = (id: string, folder?: string) => expression(`${id}=1`, "ink", { id, folder });
const folder = (id: string, inside?: string, collapsed = false): Row => ({ id, kind: "folder", title: id, collapsed, hidden: false, folder: inside });
const ids = (rows: Row[]) => rows.map((r) => r.id).join("");
// f ⊃ { a, g ⊃ { b } }, then c and d outside.
const nested = [folder("f"), row("a", "f"), folder("g", "f"), row("b", "g"), row("c"), row("d")];

describe("moving rows past their neighbours", () => {
  test("a row passes a whole folder, and several move together", () => {
    expect(ids(shiftRows(nested, ["c"], -1))).toBe("cfagbd");
    expect(ids(shiftRows(nested, ["f"], 1))).toBe("cfagbd");
    expect(ids(shiftRows(nested, ["c", "d"], -1))).toBe("cdfagb");
  });
  test("rows stop at the end of their folder, and together", () => {
    expect(ids(shiftRows(nested, ["b"], 1))).toBe("fagbcd");
    expect(ids(shiftRows(nested, ["c", "d"], 1))).toBe("fagbcd");
    expect(ids(shiftRows([row("a"), row("b"), row("c")], ["a", "c"], -1))).toBe("acb");
  });
  test("rows of different folders each move within their own", () => {
    const rows = [folder("f"), row("a", "f"), row("b", "f"), row("c"), row("d")];
    const moved = shiftRows(rows, ["b", "d"], -1);
    expect(ids(moved)).toBe("fbadc");
    expect(moved.every((r) => rows.includes(r))).toBe(true);
  });
  test("folders that contain each other lose nothing", () => {
    const loop = [folder("f", "g"), folder("g", "f"), row("a")];
    expect(shiftRows(loop, ["a"], -1)).toBe(loop);
  });
  test("a folder brings what is in it, picked or not", () => {
    expect(topRows(nested, ["f", "a", "b", "d"]).map((r) => r.id)).toEqual(["f", "d"]);
  });
});

describe("into and out of folders", () => {
  test("into the folder above at its end, else the one below at its start", () => {
    expect(placeInside(nested, ["c"])).toEqual({ ids: ["c"], to: { before: "d", folder: "f" } });
    expect(placeInside(nested, ["c", "d"])).toEqual({ ids: ["c", "d"], to: { before: null, folder: "f" } });
    expect(placeInside(nested, ["a"])).toEqual({ ids: ["a"], to: { before: "b", folder: "g" } });
    expect(placeInside(nested, ["d"])).toBeNull();
    expect(placeInside([row("a"), folder("f")], ["a"])).toEqual({ ids: ["a"], to: { before: null, folder: "f" } });
  });
  test("out of a folder to just after it, one level at a time", () => {
    expect(placeOutside(nested, ["b"])).toEqual({ ids: ["b"], to: { before: "c", folder: "f" } });
    expect(placeOutside(nested, ["g"])).toEqual({ ids: ["g"], to: { before: "c", folder: undefined } });
    expect(placeOutside(nested, ["c"])).toBeNull();
  });
});

describe("where a drag points", () => {
  const still = new Set<string>();
  test("the top quarter of a folder's header is before it, the rest inside", () => {
    expect(dropAt(nested, "f", 0.1, still)).toEqual({ before: "f", folder: undefined, mark: { id: "f", edge: "top" } });
    expect(dropAt(nested, "f", 0.5, still)).toEqual({ before: "a", folder: "f", mark: { id: "f", edge: "bottom" } });
  });
  test("the lower half of a folder's last row is its end, the row below is outside", () => {
    expect(dropAt(nested, "b", 0.8, still)).toMatchObject({ before: "c", folder: "g" });
    expect(dropAt(nested, "c", 0.2, still)).toMatchObject({ before: "c", folder: undefined });
    expect(dropAt(nested, "d", 0.8, still)).toMatchObject({ before: null, folder: undefined });
  });
  test("rows on the move are neither a target nor a neighbour", () => {
    expect(dropAt(nested, "a", 0.5, new Set(["f", "a", "g", "b"]))).toBeNull();
    expect(dropAt(nested, "a", 0.8, new Set(["g", "b"]))).toMatchObject({ before: "c", folder: "f" });
  });
});
