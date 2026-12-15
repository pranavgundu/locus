/**
 * The math editor's view. The document, caret, selection and typing rules live in
 * `crates/mathfield` (compiled to WebAssembly); this file owns what only a page can:
 * the DOM it renders into, focus, the hidden text box that receives typing and IME input,
 * the clipboard, and mouse caret placement. Await `ready` once before creating fields.
 */
import init, { Field, Outcome, renderLatex, latexFromTyping } from "./pkg/mathfield_wasm.js";
import "./mathfield.css";

export const ready: Promise<void> = Promise.all([init(), detectWideFences()]).then(() => undefined);

/** Some engines (Chromium) give a stretched bracket the box of its widest variant, whatever
 *  glyph it draws. Measure one on a hidden probe, and tell the stylesheet to take the surplus
 *  back (`.mf-wide-fences`, see mathfield.css). */
async function detectWideFences(): Promise<void> {
  try {
    await document.fonts.load('1em "LM MathML"');
    const probe = document.createElement("div");
    probe.style.cssText = "position:absolute;visibility:hidden;left:-9999px;top:0;font-size:100px";
    probe.innerHTML = '<math class="mf-math"><mrow><mo stretchy="true" lspace="0" rspace="0">(</mo><mspace height="0.845em" depth="0.345em"></mspace></mrow></math>';
    document.body.append(probe);
    const width = probe.querySelector("mo")!.getBoundingClientRect().width;
    probe.remove();
    // The glyph at this size is 0.46em wide; the widest variant 0.88em.
    document.documentElement.classList.toggle("mf-wide-fences", width > 70);
  } catch {
    // No fonts API or no document: leave the fences as the engine draws them.
  }
}

/** Retry the editor load after a failed startup, for the recovery action. */
export const retry = (): Promise<void> => init().then(() => undefined);

type Direction = "left" | "right";

type Handlers = {
  /** The document changed (typing, deleting, pasting, or `latex(...)`). */
  edit?: (field: MathField) => void;
  enter?: (field: MathField) => void;
  upOutOf?: (field: MathField) => void;
  downOutOf?: (field: MathField) => void;
  /** An arrow key tried to move past the edge of the field. */
  moveOutOf?: (dir: Direction, field: MathField) => void;
  /** Backspace or Delete had nothing left to delete in that direction. */
  deleteOutOf?: (dir: Direction, field: MathField) => void;
};

export type Config = {
  /** Space-separated words that become a symbol or structure as they are typed. */
  autoCommands?: string;
  /** Space-separated operator names kept upright. */
  autoOperatorNames?: string;
  autoSubscriptNumerals?: boolean;
  scriptsRequireOperand?: boolean;
  breakOutOfScripts?: string;
  sumStartsWithNEquals?: boolean;
  handlers?: Handlers;
  /** Replaces default handling of printable text; call `field.typedText` to type it. */
  onTypedText?: (text: string, field: MathField) => void;
  /** Called first for every key press; return true to say it was handled. */
  onKey?: (key: string, event: KeyboardEvent, field: MathField) => boolean | void;
};

const KEYS: Record<string, string> = {
  ArrowLeft: "Left", ArrowRight: "Right", ArrowUp: "Up", ArrowDown: "Down",
  Backspace: "Backspace", Delete: "Delete", Home: "Home", End: "End",
};
const WORD_KEYS: Record<string, string> = {
  ArrowLeft: "WordLeft", ArrowRight: "WordRight", Backspace: "WordBackspace", Delete: "WordDelete",
};
const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

let nextId = 1;

export class MathField {
  readonly id = nextId++;
  private readonly field = new Field();
  private readonly content: HTMLElement;
  private readonly input: HTMLTextAreaElement;
  private config: Config;
  private focused = false;
  private dragging = false;
  private composing = false;
  private readonly cleanup: (() => void)[] = [];

  constructor(readonly host: HTMLElement, config: Config = {}) {
    this.config = config;
    host.classList.add("mf-field");
    host.innerHTML = "";
    this.content = document.createElement("span");
    this.content.className = "mf-content";
    this.input = document.createElement("textarea");
    this.input.className = "mf-input";
    this.input.setAttribute("autocapitalize", "off");
    this.input.setAttribute("autocomplete", "off");
    this.input.setAttribute("autocorrect", "off");
    this.input.setAttribute("spellcheck", "false");
    this.input.setAttribute("aria-label", "Math expression");
    host.append(this.content, this.input);
    this.applyConfig();
    this.render();
    this.listen();
  }

  /** Change settings after creation (the vocabulary, behaviours, handlers). */
  configure(config: Config) {
    this.config = { ...this.config, ...config };
    this.applyConfig();
    return this;
  }

  private applyConfig() {
    const c = this.config;
    if (c.autoCommands !== undefined || c.autoOperatorNames !== undefined) {
      this.field.setWords(c.autoCommands ?? "", c.autoOperatorNames ?? "");
    }
    this.field.setBehavior(!!c.autoSubscriptNumerals, !!c.scriptsRequireOperand, c.breakOutOfScripts ?? "", !!c.sumStartsWithNEquals);
  }

  // ---- reading and writing the document ----

  latex(): string;
  latex(latex: string): this;
  latex(latex?: string): string | this {
    if (latex === undefined) return this.field.latex();
    this.field.setLatex(latex);
    this.changed();
    return this;
  }

  /** Insert LaTeX at the caret. */
  write(latex: string) {
    this.field.write(latex);
    this.changed();
    return this;
  }

  /** Insert LaTeX and put the caret in its first blank; false if it has none. */
  writeIntoBlank(latex: string): boolean {
    const blank = this.field.writeIntoBlank(latex);
    this.changed();
    return blank;
  }

  /** Type text as a keyboard would, with every typing rule. */
  typedText(text: string) {
    this.field.typeText(text);
    this.changed();
    return this;
  }

  /** Take back the last `count` typed letters (a typed word, even if it became one operator name). */
  eraseLetters(count: number) {
    this.field.eraseLetters(count);
    this.changed();
    return this;
  }

  /** The LaTeX either side of the caret. */
  latexAroundCaret(): { before: string; after: string } {
    const [before, after] = this.field.latexAroundCaret().split("\0");
    return { before, after };
  }

  isEmpty() {
    return this.field.isEmpty();
  }

  empty() {
    return this.latex("");
  }

  /** Spoken form of the document, for screen readers. */
  mathspeak() {
    return this.field.speech();
  }

  // ---- keys and the caret ----

  /** Perform a key by name: `Left`, `Right`, `Up`, `Down`, `Backspace`, `Delete`, `Home`, `End`, `Tab`. */
  keystroke(key: string, event?: Pick<KeyboardEvent, "shiftKey" | "ctrlKey" | "metaKey">) {
    const shift = !!event?.shiftKey, command = !!(event?.ctrlKey || event?.metaKey);
    if (key === "Tab") {
      if (!this.field.nextBlank() && !this.field.exitSlot()) this.config.handlers?.moveOutOf?.("right", this);
      this.render();
      return this;
    }
    const before = this.field.latex();
    const outcome = this.field.key(key, shift, command);
    this.dispatch(outcome, before);
    return this;
  }

  private dispatch(outcome: Outcome, before: string) {
    const handlers = this.config.handlers;
    switch (outcome) {
      case Outcome.LeftEdge: handlers?.moveOutOf?.("left", this); break;
      case Outcome.RightEdge: handlers?.moveOutOf?.("right", this); break;
      case Outcome.UpEdge: handlers?.upOutOf?.(this); break;
      case Outcome.DownEdge: handlers?.downOutOf?.(this); break;
      case Outcome.DeleteLeftEdge: handlers?.deleteOutOf?.("left", this); break;
      case Outcome.DeleteRightEdge: handlers?.deleteOutOf?.("right", this); break;
    }
    this.render();
    if (this.field.latex() !== before) handlers?.edit?.(this);
  }

  moveToLeftEnd() {
    this.field.moveToStart();
    this.render();
    return this;
  }

  moveToRightEnd() {
    this.field.moveToEnd();
    this.render();
    return this;
  }

  selectAll() {
    this.field.selectAll();
    this.render();
    return this;
  }

  hasSelection() {
    return this.field.hasSelection();
  }

  // ---- focus ----

  focus() {
    this.input.focus({ preventScroll: true });
    return this;
  }

  blur() {
    this.input.blur();
    return this;
  }

  /** The element that receives keyboard focus. */
  get keyboard(): HTMLTextAreaElement {
    return this.input;
  }

  /** Whether the caret is drawn inside this field's DOM, for tests and tooling. */
  get caretElement(): HTMLElement | null {
    return this.content.querySelector(".mf-caret");
  }

  /** Remove the editor from the page and return the host to a bare element. */
  destroy() {
    this.cleanup.forEach((fn) => fn());
    this.cleanup.length = 0;
    this.host.classList.remove("mf-field", "mf-focused");
    this.host.innerHTML = "";
    this.field.free();
  }

  // ---- rendering ----

  private render() {
    this.content.innerHTML = this.field.html(this.focused);
    this.paintSelection();
    this.paintCaret();
  }

  /** One band behind the whole selected run. Per-node backgrounds come out ragged, because a
   *  letter's box, a bracket's and a fraction's are different heights; the renderer only marks
   *  the nodes (`mf-sel`), and the band is measured from them here. */
  private paintSelection() {
    const nodes = Array.from(this.content.querySelectorAll(".mf-sel"));
    if (!nodes.length) return;
    const origin = this.content.getBoundingClientRect();
    let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
    for (const node of nodes) {
      const box = node.getBoundingClientRect();
      left = Math.min(left, box.left);
      right = Math.max(right, box.right);
      top = Math.min(top, box.top);
      bottom = Math.max(bottom, box.bottom);
    }
    const band = document.createElement("span");
    band.className = "mf-selection";
    band.style.cssText = `left:${left - origin.left}px;top:${top - origin.top}px;width:${right - left}px;height:${bottom - top}px`;
    this.content.append(band);
  }

  /** The nodes of a row as elements: each node's element, or the one element that holds a
   *  node with its scripts (`n` nodes). Spacing between atoms and empty-slot fillers are not nodes. */
  private units(row: Element): { el: Element; n: number }[] {
    return Array.from(row.children)
      .filter((c) => !c.classList.contains("mf-sp") && !c.classList.contains("mf-hole"))
      .map((el) => ({ el, n: Number(el.getAttribute("data-n") ?? 1) }));
  }

  /** The caret: one element, as tall as what it stands beside, placed from measured boxes. */
  private paintCaret() {
    const row = this.content.querySelector("[data-caret]");
    if (!row) return;
    const at = Number(row.getAttribute("data-caret"));
    const origin = this.content.getBoundingClientRect();
    let before: Element | null = null;
    let after: Element | null = null;
    let offset = 0;
    for (const { el, n } of this.units(row)) {
      if (offset === at) { after = el; break; }
      if (offset + n > at) { before = el.firstElementChild ?? el; break; } // between a base and its script
      offset += n;
      before = el;
    }
    const boxes = [before, after].filter((e): e is Element => !!e).map((e) => e.getBoundingClientRect());
    const hole = row.querySelector(":scope > .mf-hole")?.getBoundingClientRect();
    if (!boxes.length && hole) boxes.push(hole);
    if (!boxes.length) boxes.push(row.getBoundingClientRect());
    const top = Math.min(...boxes.map((b) => b.top));
    const bottom = Math.max(...boxes.map((b) => b.bottom));
    const own = row.getBoundingClientRect();
    // Past the room the renderer leaves after an italic letter, so the caret clears its ink.
    const room = before?.nextElementSibling?.classList.contains("mf-ic") ? before.nextElementSibling : null;
    const x = room ? room.getBoundingClientRect().right : before ? before.getBoundingClientRect().right : after ? after.getBoundingClientRect().left : hole ? hole.left : own.left;
    const caret = document.createElement("span");
    caret.className = "mf-caret";
    caret.style.cssText = `left:${x - origin.left}px;top:${top - origin.top}px;height:${bottom - top}px`;
    this.content.append(caret);
  }

  private changed() {
    this.render();
    this.config.handlers?.edit?.(this);
  }

  // ---- events ----

  private on<K extends keyof HTMLElementEventMap>(el: HTMLElement, type: K, fn: (e: HTMLElementEventMap[K]) => void, options?: AddEventListenerOptions) {
    el.addEventListener(type, fn as EventListener, options);
    this.cleanup.push(() => el.removeEventListener(type, fn as EventListener, options));
  }

  private listen() {
    const { input, host } = this;
    this.on(input, "focus", () => {
      this.focused = true;
      host.classList.add("mf-focused");
      this.render();
    });
    this.on(input, "blur", () => {
      this.focused = false;
      this.dragging = false;
      host.classList.remove("mf-focused");
      this.render();
    });
    this.on(input, "compositionstart", () => { this.composing = true; });
    this.on(input, "compositionend", () => {
      this.composing = false;
      this.flushInput();
    });
    this.on(input, "input", () => {
      if (!this.composing) this.flushInput();
    });
    this.on(input, "keydown", (e) => this.keyDown(e));
    this.on(input, "paste", (e) => {
      const text = e.clipboardData?.getData("text/plain") ?? "";
      e.preventDefault();
      if (!text) return;
      const before = this.field.latex();
      this.field.paste(text);
      this.render();
      if (this.field.latex() !== before) this.config.handlers?.edit?.(this);
    });
    const copy = (e: ClipboardEvent, cut: boolean) => {
      const selected = this.field.selectedLatex();
      if (selected === undefined || selected === null) return;
      e.clipboardData?.setData("text/plain", selected);
      e.preventDefault();
      if (cut) {
        this.field.cut();
        this.changed();
      }
    };
    this.on(input, "copy", (e) => copy(e, false));
    this.on(input, "cut", (e) => copy(e, true));
    this.on(host, "mousedown", (e) => this.mouseDown(e));
    const move = (e: MouseEvent) => this.mouseMove(e);
    const up = () => { this.dragging = false; };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", up);
    this.cleanup.push(() => { document.removeEventListener("mousemove", move); document.removeEventListener("mouseup", up); });
  }

  private flushInput() {
    const text = this.input.value;
    this.input.value = "";
    if (!text) return;
    // One character at a time, so a host's per-key logic sees what a keyboard would send.
    for (const character of text) {
      if (this.config.onTypedText) this.config.onTypedText(character, this);
      else this.typedText(character);
    }
  }

  private keyDown(e: KeyboardEvent) {
    const key = KEYS[e.key] ?? e.key;
    if (this.config.onKey?.(key, e, this)) return;
    if (e.key === "Enter") {
      e.preventDefault();
      this.config.handlers?.enter?.(this);
      return;
    }
    if (e.key === "Tab") {
      // Tab steps to the next blank, then out of the slot; at the top level the page keeps it.
      const field = this.field;
      if (e.shiftKey ? field.previousBlank() : field.nextBlank() || field.exitSlot()) {
        e.preventDefault();
        this.render();
      }
      return;
    }
    // By word: ⌥ on a Mac, Ctrl elsewhere, as in every text field on each platform.
    const byWord = MAC ? e.altKey && !e.ctrlKey && !e.metaKey : e.ctrlKey && !e.altKey && !e.metaKey;
    if (byWord && e.key in WORD_KEYS) {
      e.preventDefault();
      this.keystroke(WORD_KEYS[e.key], e);
      return;
    }
    const command = e.ctrlKey || e.metaKey;
    if (command && e.key.toLowerCase() === "a") {
      e.preventDefault();
      this.selectAll();
      return;
    }
    if (command && !(e.key in KEYS)) return; // copy, cut, paste and the host's shortcuts
    const name = KEYS[e.key];
    if (!name || e.altKey) return;
    e.preventDefault();
    this.keystroke(name, e);
  }

  /** The caret position under a point: the row it falls in and the offset among that row's nodes. */
  private position(x: number, y: number, target: EventTarget | null): { path: string; offset: number } | null {
    let el = target instanceof Element ? target : null;
    if (!el || !this.content.contains(el)) el = document.elementFromPoint(x, y);
    const row = el?.closest(".mf-row");
    if (!row || !this.content.contains(row)) return null;
    let offset = 0;
    for (const { el: child, n } of this.units(row)) {
      const box = child.getBoundingClientRect();
      if (x < box.left + box.width / 2) break;
      offset += n;
    }
    return { path: row.getAttribute("data-path") ?? "", offset };
  }

  private mouseDown(e: MouseEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const at = this.position(e.clientX, e.clientY, e.target);
    if (at) this.field.setCursor(at.path, at.offset, e.shiftKey);
    else if (!e.shiftKey) this.field.moveToEnd();
    this.dragging = true;
    this.focus();
    this.render();
  }

  private mouseMove(e: MouseEvent) {
    if (!this.dragging) return;
    const at = this.position(e.clientX, e.clientY, e.target);
    if (at && this.field.setCursor(at.path, at.offset, true)) this.render();
  }
}

/** A static rendering of LaTeX, for cells that are not being edited. */
export const renderStatic = (latex: string): string => renderLatex(latex);

/** The LaTeX that typing `text` key by key produces, with the given vocabulary. */
export const latexFromText = (text: string, config: Config): string =>
  latexFromTyping(text, config.autoCommands ?? "", config.autoOperatorNames ?? "", config.breakOutOfScripts ?? "", !!config.scriptsRequireOperand);
