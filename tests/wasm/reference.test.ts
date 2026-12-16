// The function reference (site/src/content/docs/reference.mdx) cannot drift from the engine: it is
// generated from the engine's function list (scripts/tools/reference.mjs), and every example on it
// is run here.
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
// @ts-expect-error a plain script
import { catalog, notes, page, pageFile } from "../../scripts/tools/reference.mjs";
import { call } from "./engine";

const text = readFileSync(pageFile, "utf8");
const listed = [...text.matchAll(/^\| `([^`]+)` \| /gm)].map((m) => m[1]).filter((name) => name !== "Function");
const names: string[] = catalog();

test("the page is the generated one (run node scripts/tools/reference.mjs)", () => {
  expect(text).toBe(page());
});

test("every engine function is on the page, and the page lists nothing else", () => {
  expect(new Set(listed).size).toBe(listed.length);
  expect(names.filter((name) => !listed.includes(name))).toEqual([]);
  expect(listed.filter((name) => !names.includes(name))).toEqual([]);
  expect(listed).toEqual([...listed].sort((a, b) => a.localeCompare(b)));
});

test("every note is for a function the engine has, and describes it", () => {
  for (const [name, n] of notes as Map<string, { form: string; about: string }>) {
    expect(names).toContain(name);
    expect(n.form).toContain(name.replace(/_.*/, ""));
    expect(n.about.length).toBeGreaterThan(5);
  }
});

const flat = (x: any): any => Array.isArray(x) ? x.map(flat) : x && typeof x === "object" && "value" in x ? flat(x.value) : x;
const close = (a: any, b: any): boolean =>
  Array.isArray(a) ? Array.isArray(b) && a.length === b.length && a.every((v, i) => close(v, b[i]))
    : typeof a === "number" && typeof b === "number" ? Math.abs(a - b) <= 1e-6 * Math.max(1, Math.abs(b)) : a === b;

describe("examples on the page give the values it shows", () => {
  for (const [name, n] of notes as Map<string, { example?: string; expect?: string }>) {
    if (!n.example) continue;
    test(`${name}: ${n.example}`, () => {
      const out = call({ operation: "evaluate", source: n.example });
      expect(out.error).toBeUndefined();
      if (n.expect) expect(close(flat(out.value), JSON.parse(n.expect))).toBe(true);
    });
  }
});
