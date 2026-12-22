import { beforeAll, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import init, { Field, latexFromTyping } from "../../src/mathfield/pkg/mathfield_wasm.js";
import { AUTO_COMMANDS, AUTO_OPERATOR_NAMES, SCRIPT_BREAKS } from "../../src/lib/words";

beforeAll(async () => {
  await init({ module_or_path: readFileSync(new URL("../../src/mathfield/pkg/mathfield_wasm_bg.wasm", import.meta.url)) });
});

/** LaTeX typed key by key with the app's vocabulary and behaviours. */
const typed = (text: string) => latexFromTyping(text, AUTO_COMMANDS, AUTO_OPERATOR_NAMES, SCRIPT_BREAKS, true);
/** The letters a LaTeX string reads as: `\sin` and `\operatorname{sin}` are both "sin". A structure (`\sum`, `\int`)
 *  keeps its backslash, since `cum\sum` is not the name `cumsum`. */
const letters = (latex: string) => latex.replace(/\\operatorname\{([a-z0-9]+)\}/gi, "$1").replace(/\\(?!(?:sum|prod|int|sqrt)(?![a-z]))([a-z]+)/gi, "$1");

const builtins = () => {
  const source = readFileSync(new URL("../../crates/core/src/expression/catalog.rs", import.meta.url), "utf8");
  const body = /BUILTIN_NAMES: &\[&str\] = &\[([\s\S]*?)\];/.exec(source)![1];
  return [...body.matchAll(/"([a-z0-9_]+)"/g)].map((m) => m[1]);
};

/** Names that are typing shortcuts on purpose: they become a symbol or a structure, not a word. */
const SHORTCUTS = new Set(AUTO_COMMANDS.split(" "));

test("the engine catalog is read", () => {
  expect(builtins().length).toBeGreaterThan(100);
  expect(builtins()).toContain("normaldist");
});

/** Engine names that contain a typing shortcut (`int`, `prod`) and so convert as they are typed, as in
 *  Desmos. The keypad inserts these whole; typed, the editor marks the conversion and Backspace takes it
 *  back (see below). Keep this list exact: a new entry is a new hazard, a removed one is a fix. */
const HAZARDS = ["cumsum", "integral", "integrate", "intersection", "intersections", "midpoint", "point3", "product"];

const eligible = () => builtins().filter((name) => !name.includes("_") && !SHORTCUTS.has(name));

test("every engine function name survives being typed letter by letter, except the known hazards", () => {
  const broken: string[] = [];
  for (const name of eligible()) if (letters(typed(name)) !== name) broken.push(name);
  expect(broken.sort()).toEqual([...HAZARDS].sort());
});

test("typing a hazard name marks the conversion, and one Backspace restores the letters, which then finish the word", () => {
  for (const name of HAZARDS) {
    const field = new Field();
    field.setWords(AUTO_COMMANDS, AUTO_OPERATOR_NAMES);
    field.setBehavior(true, true, SCRIPT_BREAKS, true);
    const shortcut = /(prod|int|sum)/.exec(name)![1];
    const head = name.slice(0, name.indexOf(shortcut) + shortcut.length);
    field.typeText(head);
    expect(field.html(true), name).toContain("mf-conv");
    expect(field.key("Backspace", false, false), name).toBe(1); // Outcome.Edited
    expect(field.latex(), name).toBe(head);
    expect(field.html(true), name).not.toContain("mf-conv");
    // The rest of the word, typed on, comes out as the name, digits (`point3`) included.
    field.typeText(name.slice(head.length));
    expect(letters(field.latex()), name).toBe(name);
    field.free();
  }
});

test("a plain shortcut at the start of a word is not marked", () => {
  const field = new Field();
  field.setWords(AUTO_COMMANDS, AUTO_OPERATOR_NAMES);
  field.typeText("sqrt");
  expect(field.html(true)).not.toContain("mf-conv");
  field.free();
});

test("the caret says where it is in the structure, and undo can put it back", () => {
  const field = new Field();
  field.setWords(AUTO_COMMANDS, AUTO_OPERATOR_NAMES);
  field.setLatex("\\frac{a}{bc}+x^{2}");
  expect(field.caretSpeech()).toBe("end of expression");
  field.moveToStart();
  field.key("Right", false, false);
  expect(field.caretSpeech()).toBe("in numerator, start of fraction");
  const saved = field.caretState();
  field.key("Right", false, false);
  field.key("Right", false, false);
  expect(field.caretSpeech()).toBe("in denominator");
  expect(field.restoreCaret(saved)).toBe(true);
  expect(field.caretSpeech()).toBe("in numerator, start of fraction");
  // A selection comes back too.
  field.key("Right", true, false);
  field.key("Right", true, false);
  expect(field.hasSelection()).toBe(true);
  const selected = field.caretState();
  const text = field.selectedLatex();
  expect(text).toBeTruthy();
  field.moveToEnd();
  expect(field.hasSelection()).toBe(false);
  expect(field.restoreCaret(selected)).toBe(true);
  expect(field.hasSelection()).toBe(true);
  expect(field.selectedLatex()).toBe(text);
  // A place that no longer exists is refused, not guessed.
  field.setLatex("x");
  expect(field.restoreCaret(saved)).toBe(false);
  field.free();
});

test("every engine function name survives being typed after a digit, except the known hazards", () => {
  const broken: string[] = [];
  for (const name of eligible()) {
    // `2name(x)`: a word typed after a number is still that word.
    if (!letters(typed(`2${name}(x)`)).startsWith(`2${name}`)) broken.push(name);
  }
  expect(broken.sort()).toEqual([...HAZARDS].sort());
});

test("a shortcut firing inside a longer word is the known hazard, not a regression", () => {
  // Desmos behaves the same way: `point` is po then the integral sign.
  expect(typed("point")).toBe("po\\int");
  expect(typed("pi")).toBe("\\pi");
});

test("the spoken form of pasted ASCII is exact", () => {
  const field = new Field();
  field.setWords(AUTO_COMMANDS, AUTO_OPERATOR_NAMES);
  field.setBehavior(true, true, SCRIPT_BREAKS, true);
  field.paste("sqrt(x)/2+sin(x)^2");
  expect(field.speech()).toBe("start fraction start root x end root over 2 end fraction plus sin left parenthesis x right parenthesis to the power 2 end power");
  field.free();
});

test("operators, relations and separators leave a script, typed as ASCII or as symbols", () => {
  expect(typed("{x<y^2:1")).toBe("\\left\\{x<y^{2}:1\\right\\}");
  for (const c of "+-=<>~,;:≤≥≠≈−×·÷±→") expect(typed(`x^2${c}`), c).toStartWith("x^{2}");
});

test("words the engine cannot read are not turned into symbols", () => {
  expect(AUTO_COMMANDS.split(" ")).not.toContain("approx");
});
