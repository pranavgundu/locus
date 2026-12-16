import { describe, expect, test } from "bun:test";
import { definedNames, explain, findTypos, locate, prettyError, wordsIn } from "../../src/lib/explain";

const CATALOG = ["sin", "cos", "sqrt", "length", "mean", "median", "normaldist", "derivative", "histogram", "round", "floor"];
const letters = (s: string) => [...new Set(s)];

describe("prettyError", () => {
  test("rephrases the usual slips", () => {
    expect(prettyError("expected ')' at byte 4")).toBe("A bracket is missing its partner");
    expect(prettyError("expected a value at byte 1")).toContain("Something is missing");
    expect(prettyError("unknown variable 'b'")).toBe("Unknown variable “b”");
    expect(prettyError("unsupported LaTeX command '\\blah'")).toContain("“\\blah”");
  });
});

describe("wordsIn", () => {
  test("keeps plain words of three letters, not commands or subscripts", () => {
    expect(wordsIn("sinn\\left(x\\right)").map((w) => w.word)).toEqual(["sinn"]);
    expect(wordsIn("y=\\sin\\left(x\\right)+\\theta").map((w) => w.word)).toEqual([]);
    expect(wordsIn("x_{abc}+ab").map((w) => w.word)).toEqual([]);
    expect(wordsIn("\\operatorname{lenght}\\left(a\\right)")).toEqual([{ word: "lenght", call: true }]);
    expect(wordsIn("foo+1")).toEqual([{ word: "foo", call: false }]);
  });
});

describe("findTypos", () => {
  const table: [string, string, string | undefined][] = [
    ["sinn\\left(x\\right)", "sinn", "sin"],
    ["y=sqtr\\left(x\\right)", "sqtr", "sqrt"],
    ["lenght\\left(\\left[1,2\\right]\\right)", "lenght", "length"],
    ["y=normaldst\\left(1\\right)", "normaldst", "normaldist"],
    ["a=mena\\left(\\left[1,2\\right]\\right)", "mena", "mean"],
    ["y=derivatve\\left(x,x\\right)", "derivatve", "derivative"],
    ["y=foo+1", "foo", undefined],
    ["y=hello+1", "hello", undefined],
  ];
  for (const [latex, word, want] of table) {
    test(`${latex}`, () => {
      const typos = findTypos(latex, letters(word), [], CATALOG);
      expect(typos.find((t) => t.word === word)?.suggestion).toBe(want);
    });
  }
  test("a short word is a function typo only when it is called", () => {
    expect(findTypos("y=abc", ["a", "b", "c"], [], [...CATALOG, "abs"])).toEqual([]);
    expect(findTypos("y=abc\\left(x\\right)", ["a", "b", "c"], [], [...CATALOG, "abs"])[0]).toMatchObject({ suggestion: "abs", call: true });
    expect(findTypos("y=abc", ["a", "b", "c"], ["abd"], [...CATALOG, "abs"])[0]).toMatchObject({ suggestion: "abd" });
  });
  test("a word of defined letters is not a typo", () => {
    expect(findTypos("abc+1", [], [], CATALOG)).toEqual([]);
    expect(findTypos("meen+1", ["x"], [], CATALOG)).toEqual([]);
  });
  test("a known name in another case is the engine\'s own function, not a typo", () => {
    expect(findTypos("Sin\\left(x\\right)", ["s", "i", "n"], [], CATALOG)).toEqual([]);
  });
  test("known names and keywords are left alone", () => {
    expect(findTypos("mean\\left(a\\right)", ["m", "e", "a", "n"], [], CATALOG)).toEqual([]);
    expect(findTypos("for", ["f", "o", "r"], [], CATALOG)).toEqual([]);
  });
  test("the user's own names are candidates, and win", () => {
    expect(findTypos("y=rate2+1", letters("rate2"), ["rates"], CATALOG)[0]?.suggestion).toBe("rates");
  });
  test("reports whether the word is followed by an argument list", () => {
    expect(findTypos("sinn\\left(x\\right)", ["s", "i", "n"], [], CATALOG)[0].call).toBe(true);
    expect(findTypos("sinn+1", ["s", "i", "n"], [], CATALOG)[0].call).toBe(false);
  });
});

describe("definedNames", () => {
  test("reads the left sides of definitions", () => {
    expect(definedNames(["a=3", "f\\left(x\\right)=x^2", "a_{1}=2", "x+1"])).toEqual(["a", "f", "a_1"]);
  });
});

describe("explain", () => {
  const ctx = (latex: string, undefinedLetters: string[]) => ({ latex, undefinedLetters, defined: [], catalog: CATALOG });
  test("an undefined letter inside a misspelled function names the function instead", () => {
    const p = explain("unknown variable 's'", ctx("a=sinn\\left(1\\right)", ["s", "i", "n"]));
    expect(p.message).toBeUndefined();
    expect(p.typos[0]).toMatchObject({ word: "sinn", suggestion: "sin" });
    expect(p.guide).toBe("typing/");
  });
  test("a typo with no error (sliders offered) still gets the suggestion", () => {
    expect(explain(null, ctx("y=sinn\\left(x\\right)", ["s", "i", "n"])).typos[0].suggestion).toBe("sin");
  });
  test("an unknown variable with no near name keeps the plain message", () => {
    const p = explain("unknown variable 'b'", ctx("a=b+1", ["b"]));
    expect(p).toMatchObject({ message: "Unknown variable “b”", typos: [] });
  });
  test("brackets point at the troubleshooting page and keep the byte", () => {
    expect(explain("expected ')' at byte 4", ctx("\\left(1+2", []))).toMatchObject({ byte: 4, guide: "trouble/", message: "A bracket is missing its partner" });
  });
});

describe("locate", () => {
  test("splits the source at the byte", () => {
    expect(locate("(1+2", 4)).toEqual({ before: "(1+2", after: "" });
    expect(locate("2+", 1)).toEqual({ before: "2", after: "+" });
    expect(locate("abc", 9)).toBeNull();
  });
  test("long sources are cut around the mark", () => {
    const at = locate("a".repeat(60) + "+" + "b".repeat(60), 60)!;
    expect(at.before.startsWith("…")).toBe(true);
    expect(at.after.endsWith("…")).toBe(true);
    expect(at.before.length).toBe(29);
  });
});
