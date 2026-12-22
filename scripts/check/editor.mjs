/**
 * End-to-end editor check.
 *
 * Types the editor's expression suite into a real editor field (the dev
 * harness page, driven by Playwright), verifies editor action/undo/a11y behavior,
 * then feeds the LaTeX MathQuill actually emitted to the WASM engine and
 * asserts the values the retired `src/lib/math-editor` model test expected.
 * Run with `bun run test:editor:wasm`; needs the wasm build (`bun run wasm`).
 */
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { spawn } from "node:child_process";
import { chromium } from "playwright";
import init, { engine as wasmEngine } from "../../src/wasm/locus_wasm.js";

const PORT = 5199;
// LOCUS_URL reuses a running Vite server, as the other browser checks do.
const HARNESS = `${process.env.LOCUS_URL || `http://127.0.0.1:${PORT}`}/tests/harness/input.html`;

await init({ module_or_path: await readFile(new URL("../../src/wasm/locus_wasm_bg.wasm", import.meta.url)) });
const call = (request) => JSON.parse(wasmEngine(JSON.stringify(request)));

const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ["node_modules/vite/bin/vite.js", "--port", String(PORT), "--strictPort", "--host", "127.0.0.1"], { stdio: "ignore" });
const failures = [];
let browser;
const check = (name, ok, detail) => {
  if (ok) console.log(`  ok   ${name}`);
  else {
    failures.push(name);
    console.log(`FAIL   ${name}${detail === undefined ? "" : ` — got ${JSON.stringify(detail)}`}`);
  }
};

try {
  for (let attempt = 0; ; attempt += 1) {
    try {
      if ((await fetch(HARNESS)).ok) break;
    } catch {}
    if (attempt > 150) throw new Error("vite dev server did not start");
    await new Promise((resolve) => setTimeout(resolve, 200));
  }

  browser = await chromium.launch();
  const page = await browser.newPage();
  const consoleErrors = [];
  page.on("console", (message) => message.type() === "error" && consoleErrors.push(message.text()));
  page.on("pageerror", (error) => consoleErrors.push(String(error)));
  const badResponses = [];
  page.on("response", (response) => response.status() >= 400 && badResponses.push(`${response.status()} ${response.url()}`));

  const fresh = async () => {
    await page.goto(HARNESS, { timeout: 120_000 });
    await page.waitForSelector(".mf-field");
  };
  const field = page.locator(".math-field");
  const latex = () => page.evaluate(() => window.__locus.latex);
  const events = () => page.evaluate(() => window.__locus.events);
  /** `\t` presses Tab, which steps through a template's blanks. */
  const type = async (text) => {
    await field.click();
    for (const [index, part] of text.split("\t").entries()) {
      if (index) await page.keyboard.press("Tab");
      await page.keyboard.type(part, { delay: 15 });
    }
  };
  const actions = {
    "Definite integral": "integral", "Fraction": "fraction",
    "Pi": { latex: "\\pi" }, "Greek theta": { latex: "\\theta" },
    "Greek Gamma": { latex: "\\Gamma" }, "Greek omega": { latex: "\\omega" },
    "Greek epsilon": { latex: "\\epsilon" }, "Greek Upsilon": { latex: "\\Upsilon" },
    "Euler's number": { text: "e" }, "Number 5": { text: "5" },
    "Undo typing": "undo", "Redo typing": "redo",
  };
  const performAction = label => {
    assert.ok(label in actions, `Unknown editor test action: ${label}`);
    return page.evaluate(action => window.__locus.handle.perform(action), actions[label]);
  };

  console.log("editor: field rendering and typing");
  await fresh();
  check("placeholder shows until focus", (await page.locator(".math-placeholder").textContent()) === "y=");

  await type("y=x^2");
  check("typed power", (await latex()) === "y=x^{2}", await latex());

  await fresh();
  await type("theta");
  check("autoCommands: theta", (await latex()) === "\\theta", await latex());

  await fresh();
  await type("pi");
  check("autoCommands: pi", (await latex()) === "\\pi", await latex());

  // A short Greek name must not fire inside a longer one still being typed.
  for (const [word, expected] of [
    ["upsilon", "\\upsilon"], ["epsilon", "\\epsilon"],
    ["psi", "\\psi"], ["phi", "\\phi"], ["sigma", "\\sigma"], ["xi", "\\xi"],
  ]) {
    await fresh();
    await type(word);
    check(`autoCommands: ${word}`, (await latex()).trim() === expected, await latex());
  }

  await fresh();
  await type("<=");
  check("autoCommands: <=", (await latex()) === "\\le", await latex());

  await fresh();
  await type(">=");
  check("autoCommands: >=", (await latex()) === "\\ge", await latex());

  await fresh();
  await type("a*b");
  check("asterisk writes a product", /cdot|times/.test(await latex()), await latex());

  await fresh();
  await type("1/2");
  check("slash captures the term into a fraction", (await latex()) === "\\frac{1}{2}", await latex());

  await fresh();
  await type("sqrt(x)");
  check("autoCommands: sqrt wraps its argument", (await latex()).startsWith("\\sqrt{") && (await latex()).includes("x"), await latex());

  await fresh();
  await type("sin(x)");
  check("autoOperatorNames: sin stays a function", (await latex()).includes("\\sin"), await latex());

  await fresh();
  await type("x^2");
  await page.keyboard.press("Tab");
  await page.keyboard.type("+1");
  check("Tab leaves the exponent", (await latex()) === "x^{2}+1", await latex());

  await fresh();
  await type("x^2");
  await page.waitForTimeout(1000); // it is read out once typing pauses
  const spoken = (await page.locator(".math-input .sr-only").textContent())?.trim();
  check("mathspeak live region narrates", (spoken ?? "").length > 0, spoken);

  await fresh();
  await type("abc");
  await page.keyboard.press("Meta+a");
  check("select-all highlights the math", (await page.locator(".mf-sel").count()) > 0);

  await fresh();
  await field.click();
  await page.keyboard.press("Enter");
  await page.keyboard.press("Backspace");
  const seen = await events();
  check("focus event fires", seen.includes("focus"));
  check("enter handler fires", seen.includes("enter"));
  check("backspace on an empty field reports delete-empty", seen.includes("delete-empty"));

  console.log("editor: action API");
  await fresh();
  await field.click();
  await performAction("Definite integral");
  check("integral action writes ∫₀¹", (await latex()) === "\\int_{0}^{1}", await latex());

  await fresh();
  await field.click();
  await performAction("Fraction");
  check("fraction action on an empty field", (await latex()) === "\\frac{}{}", await latex());

  await fresh();
  await field.click();
  await performAction("Pi");
  check("pi action", (await latex()) === "\\pi", await latex());

  await fresh();
  await field.click();
  await performAction("Greek theta");
  check("greek action", (await latex()) === "\\theta", await latex());

  await fresh();
  await type("ab");
  await performAction("Undo typing");
  check("undo removes a coalesced typing step", (await latex()) === "", await latex());
  await performAction("Redo typing");
  check("redo restores it", (await latex()) === "ab", await latex());
  await performAction("Number 5");
  // A digit straight after a letter is its subscript (autoSubscriptNumerals), as in Desmos.
  check("editor action appends", (await latex()) === "ab_{5}", await latex());
  await performAction("Undo typing");
  check("undo steps over a editor action", (await latex()) === "ab", await latex());

  await fresh();
  await type("ab");
  await page.keyboard.press("Control+z");
  check("keyboard undo removes typing", (await latex()) === "", await latex());
  await page.keyboard.press("Control+Shift+z");
  check("keyboard redo restores typing", (await latex()) === "ab", await latex());

  for (const [section, label] of [["Greek", "Greek Gamma"], ["Greek", "Greek omega"], ["Greek", "Greek epsilon"], ["Greek", "Greek Upsilon"], ["Numbers", "Euler's number"]]) {
    await fresh();
    await field.click();
    await performAction(label);
    const source = await latex();
    const expressions = section === "Greek"
      ? [{ id: "definition", source: `${source}=2` }, { id: "key", source: `${source}+1` }]
      : [{ id: "key", source }];
    const result = call({ operation: "scene", latex: true, viewport: { x_min: -5, x_max: 5, y_min: -5, y_max: 5 }, document: { expressions } });
    const row = result.rows.at(-1);
    check(`editor action ${label} survives the engine`, source.length > 0 && !row.error && (section !== "Greek" || row.value?.value === 3), { source, row });
  }

  await fresh();
  await type("speed_2");
  check("digits survive a function prefix underscore", (await latex()).endsWith("_{2}"), await latex());
  await fresh();
  await type("speed_");
  await page.keyboard.press("Backspace");
  check("backspace cancels a pending underscore", (await latex()) === "\\operatorname{speed}", await latex());

  await fresh();
  await field.click();
  await page.evaluate(() => {
    const data = new DataTransfer();
    data.setData("text/plain", "(cos(t),sin(t)) for 0<=t<=2*pi");
    document.activeElement.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  });
  const pasted = await latex();
  const curve = call({ operation: "scene", latex: true, viewport: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 },
    document: { expressions: [{ id: "pasted", source: pasted }] } }).rows[0];
  check("plain paste preserves a parametric domain", !curve.error && curve.graph?.segments.length > 0, pasted);

  console.log("editor: TeX spacing preserves parametric domains");
  for (const spacing of [",", ";", ":", "!"]) {
    await fresh();
    await field.click();
    await page.evaluate(spacing => window.__locus.handle.perform({
      latex: `\\left(\\sin(3t+a),\\sin(4t)\\right)\\${spacing}for\\${spacing}0\\le t\\le 2\\pi`,
    }), spacing);
    const source = await latex();
    const result = call({ operation: "scene", latex: true,
      viewport: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 },
      document: { expressions: [{ id: "a", source: "a=1" }, { id: "knot", source }] },
    });
    const row = result.rows?.find(r => r.id === "knot");
    check(`spacing \\${spacing} survives editor-to-engine round trip`, !result.error && row && !row.error && !row.missing.length && row.graph?.segments.length > 0, { source, error: result.error, row });
    check(`spacing \\${spacing} does not become a literal comma`, (source.match(/(?<!\\),/g) || []).length === 1, source);
  }

  console.log("editor: emitted latex feeds the engine");
  const expressions = [
    "speed_at((t^2,3t),t,2)",
    "x=2",
    "y=3",
    "derivative(x^2*y,x)",
    "x_1=[1,2,3]",
    "y_1=[3,5,7]",
    "y_1~m x_1+b",
    "(cos(t),sin(t)) for 0<=t<=2*pi",
    "antiderivative(x^2,x)",
    "slopefield(x-y)",
    "gradient(x^2+y^2)",
    "vectorfield(-y,x)",
    "d=[2,4,4,7,9]",
    "mean(d)",
    "normaldist([0,0],matrix([[1,0],[0,1]])).sample(3)",
    "normaldist([0,0],matrix([[1,0],[0,1]])).covariance",
    "gamma(5)",
    "polar(2,0)",
    "polarcoords((3,4))",
    "polararea0\t2*pi\t2",
    "polararclength0\tpi\t2\t2",
    "parametricslope((t,t^2),t) with t=2",
    "parametricarea((t,t^2),t,0,1)",
    "arclength((3t,4t),t,0,2)",
    "polarslope2\t2\tpi/4",
    "Q(s)=(cos(s),sin(s))",
    "Q(t) for 0<t<=2*pi",
    "ttest([5.1,4.9,5.3,5.0,5.2]).null(5).p",
  ];
  const sources = [];
  for (const text of expressions) {
    await fresh();
    await type(text);
    sources.push(await latex());
  }
  for (const [index, text] of expressions.entries()) {
    console.log(`      ${text}  ->  ${sources[index]}`);
  }
  check("gamma is not serialized as the Greek letter", !sources[16].includes("\\gamma"), sources[16]);
  check("underscored function name leaves the arguments outside the subscript", sources[0].startsWith("\\operatorname{speed}_{at}\\left("), sources[0]);
  check(
    "multiplication after an exponent stays outside it",
    sources[3] === "\\operatorname{derivative}\\left(x^{2}\\cdot y,x\\right)",
    sources[3],
  );

  const viewport = { x_min: -5, x_max: 5, y_min: -5, y_max: 5 };
  const document = { expressions: sources.map((source, index) => ({ id: String(index), source })) };
  const { rows } = call({ operation: "scene", latex: true, viewport, document });
  const value = (index) => rows[index].value;
  for (const row of rows) assert.equal(row.error, null, `expression ${row.id} (${sources[row.id]}): ${row.error}`);
  check("underscore function name survives as speed_at", value(0)?.value === 5, sources[0]);
  check("Desmos-style subscript regression parses", rows[6].regression && rows[6].regression.r_squared > 0.999, sources[6]);
  check("parametric domain keeps the for token", Boolean(rows[7].graph?.segments?.length || rows[7].graph?.connected_paths?.length), sources[7]);
  check("antiderivative plots its solution family", rows[8].graph?.segments?.length === 5, sources[8]);
  for (const index of [8, 9, 10, 11]) check(`field ${index} is present`, Boolean(rows[index].graph?.field_segments.length), sources[index]);
  check("single-letter data list name is evaluated", value(13)?.value === 5.2, sources[13]);
  check("distribution sample method survives", Boolean(value(14)), sources[14]);
  check("distribution covariance property survives", Boolean(value(15)), sources[15]);
  const gamma = value(16)?.value;
  check("gamma(5) resolves to the gamma function", typeof gamma === "number" && Math.abs(gamma - 24) < 1e-9, gamma);
  for (const [source, expected] of [
    ["polararea0\t2*pi\t2", 4 * Math.PI],
    ["polararclength0\tpi\t2\t2", 2 * Math.PI],
    ["parametricslope((t,t^2),t) with t=2", 4],
    ["parametricarea((t,t^2),t,0,1)", 1 / 3],
    ["arclength((3t,4t),t,0,2)", 10],
    ["polarslope2\t2\tpi/4", -1],
  ]) {
    const actual = value(expressions.indexOf(source))?.value;
    check(`typed ${source}`, typeof actual === "number" && Math.abs(actual - expected) < 1e-8, actual);
  }
  check("typed polar coordinates", JSON.stringify(value(expressions.indexOf("polar(2,0)"))?.value) === "[2,0]");
  check("typed inverse polar coordinates", value(expressions.indexOf("polarcoords((3,4))"))?.value?.[0] === 5);
  check("typed named path with mixed domain", rows[expressions.indexOf("Q(t) for 0<t<=2*pi")].graph?.segments?.length > 0);
  // `nu` is a Greek shortcut; inside a property name it must stay letters.
  const nullP = value(expressions.indexOf("ttest([5.1,4.9,5.3,5.0,5.2]).null(5).p"))?.value;
  check("typed .null property is not turned into ν", typeof nullP === "number" && Math.abs(nullP - 0.2301996410804968) < 1e-9, nullP);

  // The derivative row parses as (x^2)*y.
  const number = (v) => ({ type: "number", value: v });
  const derivativeScene = call({
    operation: "scene",
    latex: true,
    viewport,
    document: {
      expressions: [{ id: "deriv", source: sources[3] }],
      variables: { x: number(2), y: number(3) },
    },
  });
  check(
    "derivative of x^2*y evaluates with the product outside the exponent",
    derivativeScene.rows[0].value?.value === 12 && derivativeScene.rows[0].error === null,
    derivativeScene.rows[0],
  );

  // The worker pool may take a prepare/sample route; it must agree with the
  // direct scene call the editor test made above.
  const directRequest = { operation: "scene", latex: true, viewport, document: { expressions: [document.expressions[7]] } };
  const direct = call(directRequest);
  const prepared = call({ operation: "prepare_scene", latex: true, document: { expressions: [document.expressions[7]] } });
  const preparedRoute = prepared.fallback ? direct : call({ operation: "sample_scene", prepared, viewport });
  const directGraph = direct.rows[0].graph;
  const preparedGraph = preparedRoute.rows[0].graph;
  check("prepared route returns sampled graph output", Boolean(preparedGraph));
  check(
    "prepare/sample path matches the direct scene path",
    JSON.stringify(preparedGraph.connected_paths ?? preparedGraph.segments) === JSON.stringify(directGraph.connected_paths ?? directGraph.segments),
  );

  console.log("editor: named differentials and inference examples");
  for (const [text, expected] of [["df/dx",12],["dy/dx",12],["f'(2)",12],["f''(2)",12],
    ["ttest(3,2,1).estimate",2],["binomialdist(4,0.5).cdf(1,2)",0.625]]) {
    await fresh();
    await type(text);
    const source = await latex();
    const result = call({ operation: "scene", latex: true, viewport, document: {
      expressions: [{id:"f",source:"f(x)=x^3"},{id:"y",source:"y=x^3"},{id:"check",source}],
      variables: {x:number(2)},
    }});
    const row = result.rows.at(-1);
    check(`typed ${text} evaluates correctly`, !row.error && Math.abs(row.value?.value-expected)<1e-8, {source,row});
  }

  console.log("editor: pasted ASCII, scroll to caret, touch, composition, undo and speech");
  const pasteText = (text) => page.evaluate((text) => {
    const data = new DataTransfer();
    data.setData("text/plain", text);
    document.activeElement.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
  }, text);
  await fresh();
  await field.click();
  await pasteText("x^2/3+sqrt(x+1)");
  check("pasted ASCII builds structures", (await latex()) === "\\frac{x^{2}}{3}+\\sqrt{x+1}", await latex());
  await fresh();
  await field.click();
  await pasteText("sum_(k=1)^3 k");
  const summed = call({ operation: "scene", latex: true, viewport: { x_min: -2, x_max: 2, y_min: -2, y_max: 2 },
    document: { expressions: [{ id: "s", source: await latex() }] } }).rows[0];
  check("pasted sum_(k=1)^3 k evaluates to 6", !summed.error && summed.value?.value === 6, { source: await latex(), row: summed });
  await fresh();
  await field.click();
  await pasteText("\\frac{1}{2}");
  check("pasted LaTeX is still read as LaTeX", (await latex()) === "\\frac{1}{2}", await latex());

  await fresh();
  await field.click();
  await page.evaluate(() => window.__locus.handle.perform({ latex: Array.from({ length: 60 }, (_, i) => i + 1).join("+") }));
  await page.keyboard.type("7");
  const visible = () => page.evaluate(() => {
    const host = document.querySelector(".mf-field").getBoundingClientRect();
    const caret = document.querySelector(".mf-caret").getBoundingClientRect();
    return { scrolled: document.querySelector(".mf-field").scrollLeft, inside: caret.left >= host.left && caret.right <= host.right + 1 };
  });
  const atEnd = await visible();
  check("typing at the end of a long row scrolls the caret into view", atEnd.scrolled > 0 && atEnd.inside, atEnd);
  await page.keyboard.press("Home");
  const atStart = await visible();
  check("Home scrolls back to the start", atStart.scrolled === 0 && atStart.inside, atStart);

  await fresh();
  await field.click();
  await page.evaluate(() => window.__locus.handle.perform({ latex: "ab" }));
  await page.evaluate(() => {
    const input = document.querySelector(".mf-input");
    input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
    input.dispatchEvent(new CompositionEvent("compositionupdate", { data: "にほ", bubbles: true }));
  });
  check("a composition is previewed at the caret", (await page.locator(".mf-composition").textContent()) === "にほ");
  await page.evaluate(() => {
    const input = document.querySelector(".mf-input");
    input.value = "にほ";
    input.dispatchEvent(new CompositionEvent("compositionend", { data: "にほ", bubbles: true }));
  });
  check("the preview goes when the composition ends", (await page.locator(".mf-composition").count()) === 0);
  check("the composed text is typed", (await latex()) === "abにほ", await latex());

  // Undo puts the caret back where it was before the edit.
  await fresh();
  await type("abc");
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowLeft");
  await page.waitForTimeout(700);
  await page.keyboard.type("Z");
  await page.keyboard.press("End");
  await page.keyboard.press("Control+z");
  check("undo restores the text", (await latex()) === "abc", await latex());
  await page.keyboard.type("Y");
  check("undo restores the caret", (await latex()) === "aYbc", await latex());

  // Moving through structure is announced.
  await fresh();
  await type("1/2");
  await page.keyboard.press("ArrowLeft");
  const said = () => page.locator("[aria-live]").first().textContent();
  check("moving into a denominator is said", (await said()) === "in denominator" || (await said()) === "in denominator, start of fraction", await said());
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowLeft");
  check("moving into the numerator is said", (await said()).startsWith("in numerator"), await said());

  // A word that fires inside another is marked, and Backspace gives the letters back.
  await fresh();
  await type("point");
  check("a mid-word conversion is marked", (await page.locator(".mf-conv").count()) === 1);
  await page.keyboard.press("Backspace");
  check("Backspace takes the conversion back", (await latex()) === "point" && (await page.locator(".mf-conv").count()) === 0, await latex());

  console.log("editor: stale typed words, pending subscripts, input methods and clicks beside the math");
  await fresh();
  await type("polar");
  await pasteText("+x+1");
  await page.keyboard.type("area");
  check("a paste ends the typed word, so no template erases it", (await latex()) === "\\operatorname{polar}+x+1\\operatorname{area}", await latex());

  await fresh();
  await type("1+");
  await page.waitForTimeout(700);
  await page.keyboard.type("me");
  await page.keyboard.press("Control+z");
  await page.keyboard.type("di");
  await page.waitForSelector("[role=option]");
  await page.keyboard.press("Tab");
  check("completion after undo keeps what was not typed for it", (await latex()).startsWith("1+"), await latex());

  await fresh();
  await type("1+speed_");
  const first = await page.locator(".mf-num").first().boundingBox();
  await page.mouse.click(first.x + 1, first.y + first.height / 2);
  await page.keyboard.type("y");
  check("a pending underscore is written before a click moves the caret", (await latex()) === "y1+\\operatorname{speed}_{}", await latex());

  await fresh();
  await type("speed_");
  await pasteText("+1");
  check("a pending underscore is written before a paste", (await latex()) === "\\operatorname{speed}_{+1}", await latex());

  await fresh();
  await type("x+12");
  const seenBefore = (await events()).filter((e) => e === "enter").length;
  await page.evaluate(() => {
    const input = document.querySelector(".mf-input");
    for (const [key, isComposing] of [["Backspace", true], ["ArrowLeft", true], ["Enter", true], ["Enter", false]]) {
      input.dispatchEvent(new KeyboardEvent("keydown", { key, isComposing, keyCode: 229, bubbles: true, cancelable: true }));
    }
  });
  await page.keyboard.type("3");
  check("keys an input method is using leave the document alone",
    (await latex()) === "x+123" && (await events()).filter((e) => e === "enter").length === seenBefore, await latex());

  await fresh();
  await type("abc");
  const letter = await page.locator(".mf-var").first().boundingBox();
  const hostBox = await page.locator(".mf-field").boundingBox();
  await page.mouse.click(letter.x + 1, hostBox.y + 1);
  await page.keyboard.type("Q");
  check("a click above the math places the caret by its x", (await latex()) === "Qabc", await latex());

  // Touch: a tap places the caret, a drag scrolls and does not.
  const touchContext = await browser.newContext({ hasTouch: true, viewport: { width: 800, height: 600 } });
  const touch = await touchContext.newPage();
  await touch.goto(HARNESS, { timeout: 120_000 });
  await touch.waitForSelector(".mf-field");
  await touch.evaluate(() => window.__locus.handle.perform({ latex: "abcdef" }, false));
  const box = await touch.locator(".mf-field").boundingBox();
  await touch.touchscreen.tap(box.x + 1, box.y + box.height / 2);
  await touch.keyboard.type("Q");
  check("a tap places the caret and focuses", await touch.evaluate(() => window.__locus.latex) === "Qabcdef", await touch.evaluate(() => window.__locus.latex));
  await touchContext.close();

  check("no failed asset requests (fonts, css, wasm)", badResponses.length === 0, badResponses);
  check("no console errors", consoleErrors.length === 0, consoleErrors);

  if (process.env.LOCUS_SCREENSHOT) await page.screenshot({ path: process.env.LOCUS_SCREENSHOT, fullPage: true });
} finally {
  await browser?.close();
  server?.kill();
}

if (failures.length) {
  console.error(`\n${failures.length} check(s) failed: ${failures.join("; ")}`);
  process.exit(1);
}
console.log("\nEditor-to-WASM checks passed: typed expressions, actions, undo, a11y, and direct/worker scene parity.");
