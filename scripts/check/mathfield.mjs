/**
 * The math field's view in a real page: the caret and selection band, clicks, drags, taps,
 * on-screen keyboards and focus, in Chromium and WebKit. The document's own rules are tested
 * in `crates/mathfield`. Run with `bun run test:mathfield`; needs `bun run wasm:mathfield`.
 */
import { existsSync } from "node:fs";
import { spawn } from "node:child_process";
import { chromium, webkit } from "playwright";

const PORT = 5198;
// LOCUS_URL reuses a running Vite server, as the other browser checks do.
const HARNESS = `${process.env.LOCUS_URL || `http://127.0.0.1:${PORT}`}/tests/harness/input.html`;
const MAC = process.platform === "darwin";
const server = process.env.LOCUS_URL ? null : spawn(process.execPath, ["node_modules/vite/bin/vite.js", "--port", String(PORT), "--strictPort", "--host", "127.0.0.1"], { stdio: "ignore" });
const failures = [];

async function run(engine) {
  const name = engine.name();
  const check = (what, ok, detail) => {
    if (ok) return console.log(`  ok   ${name}: ${what}`);
    failures.push(`${name}: ${what}`);
    console.log(`FAIL   ${name}: ${what}${detail === undefined ? "" : ` — got ${JSON.stringify(detail)}`}`);
  };
  const browser = await engine.launch();
  try {
    const context = await browser.newContext({ viewport: { width: 800, height: 600 } });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(String(error)));
    const press = (...keys) => keys.reduce((done, key) => done.then(() => page.keyboard.press(key)), Promise.resolve());
    const latex = () => page.evaluate(() => window.__locus.latex);
    const box = (selector, nth = 0) => page.locator(selector).nth(nth).boundingBox();
    const height = async (selector) => (await box(selector))?.height ?? 0;
    /** A fresh field holding `source`, focused with the caret at its end. */
    const load = async (source = "") => {
      await page.goto(HARNESS, { timeout: 120_000 });
      await page.waitForSelector(".mf-field");
      if (source) await page.evaluate((text) => window.__locus.handle.perform({ latex: text }), source);
      else await page.locator(".mf-field").click();
      await page.waitForSelector(".mf-caret", { state: "attached" });
    };
    const select = (from, to) => page.evaluate(([a, b]) => {
      // Shift+arrows from the start, as a reader would.
      const input = document.querySelector(".mf-input");
      const key = (k, shiftKey = false) => input.dispatchEvent(new KeyboardEvent("keydown", { key: k, shiftKey, bubbles: true, cancelable: true }));
      key("Home");
      for (let i = 0; i < a; i += 1) key("ArrowRight");
      for (let i = a; i < b; i += 1) key("ArrowRight", true);
    }, [from, to]);

    // ---- the caret and the band ----
    for (const source of ["x\\ ", "x-", "a.", "x=", "a\\cdot", "\\ "]) {
      await load(source);
      check(`the caret is a line high after ${JSON.stringify(source)}`, (await height(".mf-caret")) >= 20, await height(".mf-caret"));
    }
    await load("x\\ y");
    const width = (await box(".mf-math")).width;
    await page.evaluate(() => document.querySelector(".mf-input").blur());
    check("focus does not move the math", Math.abs((await box(".mf-math")).width - width) < 0.01);
    check("a selection is a line high over a space", (await select(1, 2), await height(".mf-selection")) === 0);
    await load("x\\ y");
    await select(1, 2);
    check("a selected space shows", (await height(".mf-selection")) >= 20, await height(".mf-selection"));
    await page.evaluate(() => document.querySelector(".mf-input").blur());
    check("a selection is hidden without focus", !(await page.locator(".mf-selection").isVisible()));
    await load("\\sum_{n=1}^{5}n");
    await press("Shift+Home");
    const band = await box(".mf-selection"), upper = await box(".mf-upper"), lower = await box(".mf-lower");
    check("a selected sum is covered with its limits", band.y <= upper.y + 0.5 && band.y + band.height >= lower.y + lower.height - 0.5);
    await load("x'''");
    const primes = [(await box(".mf-caret")).x];
    for (let i = 0; i < 3; i += 1) { await press("ArrowLeft"); primes.push((await box(".mf-caret")).x); }
    check("the caret moves through primes", primes.every((x, i) => !i || x < primes[i - 1] - 1), primes);
    await load("\\left.x\\right|_{0}");
    check("a null delimiter is not a full stop", !(await page.locator(".mf-math").textContent()).includes("."));

    // ---- clicks ----
    const clickIn = async (selector, nth, fx, dy = 0) => {
      const b = await box(selector, nth);
      await page.mouse.click(b.x + b.width * fx, b.y + b.height / 2 + dy);
    };
    await load("abcdef+\\frac{a}{b}");
    await clickIn(".mf-var", 1, 0.8);
    await page.keyboard.type("Q");
    check("a click on a letter keeps the focus and places the caret", (await latex()).startsWith("abQcdef"), await latex());
    await load("\\frac{1}{}");
    await clickIn(".mf-denom .mf-hole", 0, 0.5);
    await page.keyboard.type("7");
    check("a click on an empty slot types into it", (await latex()) === "\\frac{1}{7}", await latex());
    await load("\\frac{}{}");
    const hole = await box(".mf-hole", 0);
    await page.mouse.click(hole.x + hole.width / 2, hole.y - 3);
    await page.keyboard.type("4");
    check("a click just off an empty slot is in it", (await latex()) === "\\frac{4}{}", await latex());
    await load("\\frac{a+b+c+d+e+f}{2}");
    const wide = await box(".mf-frac"), two = await box(".mf-denom .mf-num");
    await page.mouse.click(wide.x + 12, two.y + two.height / 2);
    await page.keyboard.type("7");
    check("a click beside a short denominator is in it", (await latex()).endsWith("{72}"), await latex());
    await load("\\left(a+b+c+d\\right)+1");
    await clickIn(".mf-var", 1, 0.8, 16);
    await page.keyboard.type("7");
    check("a click below a bracket's contents is still among them", (await latex()).startsWith("\\left(a+b7") || (await latex()).startsWith("\\left(a+b_{7}"), await latex());
    await load("x^{a+b+c+d+e+f}+1");
    await clickIn(".mf-var", 0, 0.9);
    await page.keyboard.type("y");
    check("a click after a base with an exponent goes between them", (await latex()).startsWith("xy^{"), await latex());
    await load("f'\\left(x\\right)");
    await clickIn(".mf-var", 0, 0.9);
    await page.keyboard.type("g");
    check("a click between a letter and its prime", (await latex()).startsWith("fg'"), await latex());

    await load("abcdef");
    const b = await box(".mf-var", 1), e = await box(".mf-var", 4);
    await page.mouse.move(b.x + 1, b.y + 5);
    await page.mouse.down();
    await page.mouse.move(e.x + 1, e.y + 5, { steps: 4 });
    await page.mouse.up();
    await page.keyboard.type("Z");
    check("a drag selects", (await latex()) === "aZef", await latex());
    await load("abc+de");
    await page.mouse.move(b.x + 1, b.y + 5);
    await page.mouse.down();
    await page.mouse.move(b.x + 3, b.y + 5);
    await page.mouse.up();
    check("a wobble is not a drag", (await page.locator(".mf-selection").count()) === 0);
    const c = await box(".mf-var", 2);
    await page.mouse.dblclick(c.x + c.width * 0.8, c.y + 5);
    await page.keyboard.type("z");
    check("a double click selects the word", (await latex()) === "z+de", await latex());
    await clickIn(".mf-var", 0, 0.5);
    await page.waitForTimeout(600);
    const first = await box(".mf-var");
    await page.mouse.click(first.x + 2, first.y + 5, { clickCount: 3 });
    await page.keyboard.type("q");
    check("a triple click selects everything", (await latex()) === "q", await latex());
    await load("abc");
    await press("Shift+Home");
    await page.mouse.click(first.x + 2, first.y + 5, { button: "right" });
    check("a right click keeps the focus and the selection", await page.evaluate(() => document.activeElement?.className === "mf-input" && !!document.querySelector(".mf-selection")));

    // ---- a long expression ----
    const long = Array.from({ length: 60 }, (_, i) => i + 10).join("+");
    await load(long);
    await press("Home");
    const field = await box(".mf-field");
    const scroll = () => page.evaluate(() => document.querySelector(".mf-field").scrollLeft);
    await page.mouse.move(field.x + field.width - 6, field.y + field.height / 2);
    await page.mouse.down();
    await page.mouse.move(field.x + field.width - 5, field.y + field.height / 2);
    check("a press near the edge does not scroll", (await scroll()) <= 1, await scroll());
    await page.mouse.move(field.x + field.width + 40, field.y + field.height / 2);
    const early = await scroll();
    await page.waitForTimeout(400);
    check("a drag held past the edge keeps scrolling", (await scroll()) > early + 60, [early, await scroll()]);
    await page.mouse.up();
    await press("End");
    await page.evaluate(() => { document.querySelector(".mf-field").style.width = "200px"; });
    await page.waitForTimeout(100);
    const inView = (selector) => page.evaluate((s) => {
      const host = document.querySelector(".mf-field").getBoundingClientRect(), it = document.querySelector(s).getBoundingClientRect();
      return it.right <= host.right + 1 && it.left >= host.left - 1;
    }, selector);
    check("the caret stays in view when the field narrows", await inView(".mf-caret"));
    await page.evaluate(() => {
      const input = document.querySelector(".mf-input");
      input.dispatchEvent(new CompositionEvent("compositionstart", { bubbles: true }));
      input.dispatchEvent(new CompositionEvent("compositionupdate", { bubbles: true, data: "にほんご" }));
    });
    check("a composition at the edge is in view", await inView(".mf-composition"));

    // ---- keys ----
    const row = async (source, keys, wanted, what) => {
      await load(source);
      await press(...keys);
      check(what, (await latex()) === wanted, await latex());
    };
    await row("abc", ["Shift+ArrowUp", "x"], "x", "Shift+Up selects to the start");
    await row("\\frac{ab}{}c", ["Home", "ArrowRight", "Shift+ArrowRight", "Shift+ArrowRight", "Tab", "Tab", "z"], "\\frac{ab}{}zc", "Tab out of a slot drops the selection");
    if (MAC) {
      await row("abc+de", ["ArrowLeft", "Meta+Backspace"], "e", "Cmd+Backspace deletes to the start");
      await row("abc", ["Control+a", "x"], "xabc", "Ctrl+A goes to the start on a Mac");
    }
    check("the field's content is described", (await load("a+b"), await page.locator(".mf-input").getAttribute("aria-description")).includes("plus"));
    const native = (inputType) => page.evaluate((type) => document.querySelector(".mf-input").dispatchEvent(new InputEvent("beforeinput", { inputType: type, bubbles: true, cancelable: true })), inputType);
    await load("abc");
    await native("deleteContentBackward");
    check("a deletion without a key press deletes", (await latex()) === "ab", await latex());
    await press("Shift+Home");
    await native("insertLineBreak");
    check("a line break is Enter", (await latex()) === "ab" && await page.evaluate(() => window.__locus.events.includes("enter")));
    check("no page errors", errors.length === 0, errors);

    // ---- touch ----
    const touchContext = await browser.newContext({ hasTouch: true, viewport: { width: 800, height: 600 } });
    const touch = await touchContext.newPage();
    await touch.goto(HARNESS, { timeout: 120_000 });
    await touch.waitForSelector(".mf-field");
    await touch.evaluate(() => window.__locus.handle.perform({ latex: "abc+de" }, false));
    const letter = await touch.locator(".mf-var").first().boundingBox();
    await touch.touchscreen.tap(letter.x + 2, letter.y + 5);
    await touch.keyboard.type("Q");
    check("a tap places the caret", await touch.evaluate(() => window.__locus.latex) === "Qabc+de");
    await touch.waitForTimeout(400);
    await touch.touchscreen.tap(letter.x + 2, letter.y + 5);
    await touch.touchscreen.tap(letter.x + 2, letter.y + 5);
    await touch.keyboard.type("w");
    check("a double tap selects the word", await touch.evaluate(() => window.__locus.latex) === "w+de", await touch.evaluate(() => window.__locus.latex));
  } finally {
    await browser.close();
  }
}

try {
  for (let attempt = 0; ; attempt += 1) {
    try {
      if ((await fetch(HARNESS)).ok) break;
    } catch {}
    if (attempt > 150) throw new Error("vite dev server did not start");
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  const engines = [chromium, webkit].filter((engine) => {
    // Chromium is required, as everywhere; WebKit runs where it is installed.
    if (engine === chromium || existsSync(engine.executablePath())) return true;
    console.log(`${engine.name()}: not installed (bunx playwright install ${engine.name()}); skipped`);
    return false;
  });
  await Promise.all(engines.map(run));
} finally {
  server?.kill();
}
if (failures.length) {
  console.error(`\n${failures.length} math field checks failed.`);
  process.exit(1);
}
console.log("\nMath field checks passed.");
