import { describe, expect, test } from "bun:test";
import { colorFieldError, definedNames, definedTwice, definesBuiltIn, explain, findTypos, locate, nameLatex, prettyError, readsAsTyped, rowError, sliderOffers, wordsIn } from "../../src/lib/explain";

const CATALOG = ["sin", "cos", "sqrt", "length", "mean", "median", "normaldist", "derivative", "histogram", "round", "floor"];
const letters = (s: string) => [...new Set(s)];

describe("prettyError", () => {
  test("rephrases the usual slips", () => {
    expect(prettyError("expected ')' at byte 4")).toBe("A bracket is missing its partner");
    expect(prettyError("expected a value at byte 1")).toContain("Something is missing");
    expect(prettyError("unknown variable 'b'")).toBe("Unknown variable “b”");
    expect(prettyError("unsupported LaTeX command '\\blah'")).toBe("“blah” isn't supported.");
    expect(prettyError("expected 'in' or '=' at byte 12")).toContain("its list");
    expect(prettyError("expected end of expression at byte 5")).toContain("extra bracket");
    expect(prettyError("'a' is defined in terms of itself")).toBe("“a” is defined in terms of itself");
  });
  test("a function keeps the case it was typed in", () => {
    expect(prettyError("f expects 1 argument")).toBe("f expects 1 value in its brackets");
    expect(prettyError("rgb expects a three-coordinate point")).toStartWith("rgb");
    expect(prettyError("a is already defined in row 3")).toStartWith("a is");
  });
  test("a Color field's mistake says so in the row, and is plain under the field", () => {
    expect(prettyError("color field: unknown variable 'C'")).toBe("Color field: Unknown variable “C”");
    expect(colorFieldError("color field: unknown variable 'C'")).toBe("Unknown variable “C”");
    expect(colorFieldError("unknown variable 'C'")).toBeNull();
  });
});

describe("rowError and sliderOffers", () => {
  test("letters and Greek letters are offers, other names are errors", () => {
    expect(rowError({ error: "unknown variable 'k'", missing: ["k"] })).toBeNull();
    expect(rowError({ error: null, missing: ["alpha", "q_1"] })).toBeNull();
    expect(rowError({ error: null, missing: ["sin"] })).toBe("unknown variable 'sin'");
    expect(rowError({ error: null, missing: ["k", "speed"] })).toBe("unknown variable 'speed'");
    expect(rowError({ error: "expected a value at byte 1", missing: [] })).toBe("expected a value at byte 1");
    expect(rowError(undefined)).toBeNull();
  });
  test("offers what a slider can define, not the letters of a misspelled call", () => {
    expect(sliderOffers(["alpha", "k", "sin", "x"], "y=k\\alpha\\sin", [])).toEqual(["alpha", "k"]);
    const typos = [{ word: "average", suggestion: "mean", call: true }];
    expect(sliderOffers(["a", "e", "g"], "average\\left(\\left[1,2\\right]\\right)", typos)).toEqual([]);
    expect(sliderOffers(["a", "e", "g"], "g\\cdot average\\left(\\left[1,2\\right]\\right)", typos)).toEqual(["g"]);
  });
  test("a name becomes LaTeX that defines it", () => {
    expect(["a", "q_1", "q_12", "alpha", "alpha_1"].map(nameLatex)).toEqual(["a", "q_{1}", "q_{12}", "\\alpha", "\\alpha_{1}"]);
  });
  test("definitions the engine refuses are noticed", () => {
    expect(definesBuiltIn("'e' is a built-in constant; choose another name")).toBe(true);
    expect(definesBuiltIn("unknown variable 'e'")).toBe(false);
    expect(definedTwice("'a_1' is already defined in another row")).toBe("a_1");
    expect(definedTwice("'a' is defined in terms of itself")).toBeNull();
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
  test("avg and average mean the mean", () => {
    for (const word of ["avg", "average"]) expect(findTypos(`${word}\\left(a\\right)`, letters(word), [], ["arg", ...CATALOG])[0]).toMatchObject({ suggestion: "mean", call: true });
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
  test("a function's name alone, defined, or with its brackets in the exponent or base", () => {
    expect(explain("unknown variable 'sin'", ctx("y=\\sin", ["sin"])).message).toBe("“sin” needs something to work on, like sin(x)");
    expect(explain("unknown variable 'length'", ctx("length=5", ["length"])).message).toBe("“length” is a built-in function. Choose another name");
    expect(explain("unknown variable 'sin'", ctx("y=\\sin^{-1\\left(x\\right)}", ["sin"])).message).toContain("in the exponent");
    expect(explain("expected a value at byte 9", ctx("y=\\log_{2\\left(x\\right)}", [])).message).toContain("in the base");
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

test("a mark is shown only in text that reads as it was typed", () => {
  expect(readsAsTyped("y=sin (x)+", "y=\\sin\\left(x\\right)+")).toBe(true);
  expect(readsAsTyped("logbase((),(2(x)))", "\\log_{2\\left(x\\right)}")).toBe(false);
  expect(readsAsTyped("sum((n+),n,(1),(3))", "\\sum_{n=1}^{3}n+")).toBe(false);
});
