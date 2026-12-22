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
  /** The caret or selection moved without the document changing (keys, a click or a tap). */
  moved?: (field: MathField) => void;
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
  /** Called with clipboard text before it is pasted; return true to say it was handled. */
  onPaste?: (text: string, field: MathField) => boolean;
};

const KEYS: Record<string, string> = {
  ArrowLeft: "Left", ArrowRight: "Right", ArrowUp: "Up", ArrowDown: "Down",
  Backspace: "Backspace", Delete: "Delete", Home: "Home", End: "End",
};
const WORD_KEYS: Record<string, string> = {
  ArrowLeft: "WordLeft", ArrowRight: "WordRight", Backspace: "WordBackspace", Delete: "WordDelete",
};
/** Emacs-style moves every Mac text field has. Ctrl+K and Ctrl+D are the app's own shortcuts. */
const MAC_CONTROL: Record<string, string> = { a: "Home", e: "End", b: "Left", f: "Right", h: "Backspace" };
/** What an on-screen keyboard's deletions are, as key presses. */
const DELETIONS: Record<string, KeyboardEventInit> = {
  deleteContentBackward: { key: "Backspace" },
  deleteContentForward: { key: "Delete" },
  deleteWordBackward: { key: "Backspace", altKey: true, ctrlKey: true },
  deleteWordForward: { key: "Delete", altKey: true, ctrlKey: true },
};
const MAC = typeof navigator !== "undefined" && /Mac|iPhone|iPad/.test(navigator.platform);

let nextId = 1;
/** A touch that moves less than this many pixels is a tap, not a scroll. */
const TAP_SLOP = 8;
/** A mouse press that moves less than this is a click, not a drag. */
const DRAG_SLOP = 3;
/** A second tap this soon (ms) and this near (px) selects a word. */
const DOUBLE_TAP = { time: 350, distance: 24 };
/** How far (em) the line a caret or a selection fills reaches above and below the baseline. */
const LINE = { above: 0.8, below: 0.2 };

type Point = { x: number; y: number };

/** Hand the document its vocabulary and behaviours. */
function configure(field: Field, c: Config) {
  if (c.autoCommands !== undefined || c.autoOperatorNames !== undefined) field.setWords(c.autoCommands ?? "", c.autoOperatorNames ?? "");
  field.setBehavior(!!c.autoSubscriptNumerals, !!c.scriptsRequireOperand, c.breakOutOfScripts ?? "", !!c.sumStartsWithNEquals);
}

/** How far a point is from a box; 0 inside it. */
const distance = (box: DOMRect, { x, y }: Point) =>
  Math.hypot(Math.max(box.left - x, 0, x - box.right), Math.max(box.top - y, 0, y - box.bottom));

export class MathField {
  readonly id = nextId++;
  private readonly field = new Field();
  private readonly content: HTMLElement;
  private readonly input: HTMLTextAreaElement;
  private config: Config;
  private focused = false;
  private destroyed = false;
  private dragging = false;
  /** Where the mouse went down, until it has moved far enough to be a drag. */
  private press: Point | null = null;
  /** Keeps a drag held beyond the field's edge scrolling. */
  private dragTimer: ReturnType<typeof setInterval> | undefined;
  /** The caret is being placed by the pointer: what is under it must not scroll away. */
  private pointing = false;
  /** The last pointer was a finger, whose taps are placed on `pointerup`. */
  private touching = false;
  private lastTap: (Point & { at: number }) | null = null;
  /** A touch that has not yet moved far enough to be a scroll. */
  private tap: { id: number; x: number; y: number } | null = null;
  /** The touch that just ended placed the caret, so nothing else may come of it. */
  private tapped = false;
  private composing = false;
  private preview = "";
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
    configure(this.field, this.config);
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

  /** Paste text as the clipboard would: LaTeX as it is, anything else by the pasting rules. */
  paste(text: string) {
    this.field.paste(text);
    this.changed();
    return this;
  }

  /** Square the selection or the operand before the caret; nothing without one. */
  square() {
    this.field.square();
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

  /** Where the caret is in the structure, for a screen reader to say when it moves:
   *  `in numerator, start of fraction`, `in denominator, end of fraction`, `start of expression`. */
  describeCaret() {
    return this.field.caretSpeech();
  }

  /** The caret and selection as text, to hand back to `restoreCaret` (undo keeps them). */
  caretState() {
    return this.field.caretState();
  }

  /** Put the caret and selection back; false if the document no longer has that place. */
  restoreCaret(state: string) {
    const ok = this.field.restoreCaret(state);
    this.render();
    return ok;
  }

  // ---- keys and the caret ----

  /** Perform a key by name: `Left`, `Right`, `Up`, `Down`, `Backspace`, `Delete`, `Home`, `End`, `Tab`. */
  keystroke(key: string, event?: Pick<KeyboardEvent, "shiftKey" | "ctrlKey" | "metaKey">) {
    const shift = !!event?.shiftKey, command = !!(event?.ctrlKey || event?.metaKey);
    if (key === "Tab") {
      if (!this.field.nextBlank() && !this.field.exitSlot()) this.config.handlers?.moveOutOf?.("right", this);
      this.render();
      this.config.handlers?.moved?.(this);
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
    if (this.destroyed) return; // a handler replaced this field
    this.render();
    if (this.field.latex() !== before) handlers?.edit?.(this);
    else handlers?.moved?.(this);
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
    this.config.handlers?.moved?.(this);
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
    if (this.destroyed) return;
    this.destroyed = true;
    this.cleanup.forEach((fn) => fn());
    this.cleanup.length = 0;
    this.host.classList.remove("mf-field", "mf-focused");
    this.host.innerHTML = "";
    this.field.free();
  }

  // ---- rendering ----

  private render() {
    this.content.innerHTML = this.field.html(this.focused);
    // The text box is always empty; what the field holds is told through its description.
    this.input.setAttribute("aria-description", this.field.speech() || "empty");
    this.paint();
  }

  /** Draw what is placed from measured boxes; again when the field or its text changes size. */
  private paint() {
    this.paintSelection();
    this.paintCaret();
    this.painted = this.size();
    this.markCut();
  }

  /** Say which ends of a long expression lie out of view; the stylesheet fades them. */
  private markCut() {
    const { host } = this;
    const past = host.scrollWidth - host.clientWidth - host.scrollLeft;
    host.classList.toggle("mf-cut-left", host.scrollLeft > 1);
    host.classList.toggle("mf-cut-right", past > 1);
  }

  private painted = "";
  private size = () => [this.host.clientWidth, this.content.offsetWidth, this.content.offsetHeight].join();

  /** The line a row's text stands on, from its baseline mark: a caret or a selection is never
   *  shorter, whatever it is beside (a space, a minus sign, a full stop). */
  private line(row: Element | null | undefined): { top: number; bottom: number } | null {
    const base = row?.querySelector(":scope > .mf-base")?.getBoundingClientRect();
    if (!row || !base) return null;
    const size = parseFloat(getComputedStyle(row).fontSize);
    return { top: base.bottom - LINE.above * size, bottom: base.bottom + LINE.below * size };
  }

  /** One band behind the whole selected run. Per-node backgrounds come out ragged, because a
   *  letter's box, a bracket's and a fraction's are different heights; the renderer only marks
   *  the nodes (`mf-sel`), and the band is measured from them here. */
  private paintSelection() {
    this.content.querySelector(".mf-selection")?.remove();
    const nodes = Array.from(this.content.querySelectorAll(".mf-sel"));
    if (!nodes.length) return;
    const origin = this.content.getBoundingClientRect();
    let left = Infinity, right = -Infinity, top = Infinity, bottom = -Infinity;
    for (const node of nodes) {
      const box = node.getBoundingClientRect();
      // Several primes are one glyph; only the selected share of it counts.
      const total = Number(node.getAttribute("data-primes") ?? 1);
      const [from, to] = (node.getAttribute("data-marked") ?? `0 ${total}`).split(" ").map(Number);
      left = Math.min(left, box.left + (box.width * from) / total);
      right = Math.max(right, box.left + (box.width * to) / total);
      top = Math.min(top, box.top);
      bottom = Math.max(bottom, box.bottom);
    }
    // The row that holds the selection is the first with a baseline mark around a marked node.
    let row = nodes[0].parentElement?.closest(".mf-row");
    while (row && !row.querySelector(":scope > .mf-base")) row = row.parentElement?.closest(".mf-row");
    const line = this.line(row);
    if (line) {
      top = Math.min(top, line.top);
      bottom = Math.max(bottom, line.bottom);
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
    this.content.querySelector(".mf-caret")?.remove();
    const row = this.content.querySelector("[data-caret]");
    if (!row) return;
    const at = Number(row.getAttribute("data-caret"));
    const origin = this.content.getBoundingClientRect();
    let before: Element | null = null;
    let after: Element | null = null;
    let offset = 0;
    /** Inside a run of primes, which is one glyph. */
    let within: number | null = null;
    for (const { el, n } of this.units(row)) {
      if (offset === at) { after = el; break; }
      if (offset + n > at) { // between a base and its script or primes
        const { letter, primes } = this.group(el);
        before = letter;
        if (primes) {
          const box = primes.getBoundingClientRect();
          const total = Number(primes.getAttribute("data-primes"));
          within = box.left + (box.width * Math.min(at - offset - 1, total)) / total;
        }
        break;
      }
      offset += n;
      before = el;
    }
    const boxes = [before, after].filter((e): e is Element => !!e).map((e) => e.getBoundingClientRect());
    const hole = row.querySelector(":scope > .mf-hole")?.getBoundingClientRect();
    if (!boxes.length && hole) boxes.push(hole);
    if (!boxes.length) boxes.push(row.getBoundingClientRect());
    const line = this.line(row);
    const top = Math.min(...boxes.map((b) => b.top), line?.top ?? Infinity);
    const bottom = Math.max(...boxes.map((b) => b.bottom), line?.bottom ?? -Infinity);
    const own = row.getBoundingClientRect();
    // Past the room the renderer leaves after an italic letter, so the caret clears its ink.
    const room = before?.nextElementSibling?.classList.contains("mf-ic") ? before.nextElementSibling : null;
    const x = within !== null ? within : room ? room.getBoundingClientRect().right : before ? before.getBoundingClientRect().right : after ? after.getBoundingClientRect().left : hole ? hole.left : own.left;
    const caret = document.createElement("span");
    caret.className = "mf-caret";
    caret.style.cssText = `left:${x - origin.left}px;top:${top - origin.top}px;height:${bottom - top}px`;
    this.content.append(caret);
    this.caretAt = { x: x - origin.left, top: top - origin.top, height: bottom - top };
    this.scrollToCaret(x, this.pointing ? 0 : 24);
    this.paintComposition();
  }

  /** Where the caret is, in `content` coordinates, for the composition preview. */
  private caretAt: { x: number; top: number; height: number } | null = null;

  /** The text of an input method's composition, drawn at the caret until it is committed. The
   *  hidden text box follows the caret too, so the system's candidate window opens beside it. */
  private paintComposition() {
    this.content.querySelector(".mf-composition")?.remove();
    const at = this.caretAt;
    if (!at) return;
    this.input.style.left = `${this.content.offsetLeft + at.x}px`;
    this.input.style.top = `${this.content.offsetTop + at.top}px`;
    if (!this.preview) return;
    const span = document.createElement("span");
    span.className = "mf-composition";
    span.textContent = this.preview;
    span.style.cssText = `left:${at.x}px;top:${at.top}px;min-height:${at.height}px`;
    this.content.append(span);
    this.scrollToCaret(span.getBoundingClientRect().right, 0);
  }

  /** A group's letter (or structure), apart from the scripts and primes that attach to it. */
  private group(el: Element): { letter: Element; primes: Element | null } {
    const base = el.firstElementChild ?? el;
    return {
      // Drawn with room after it or with primes, the base is a bare row of its own.
      letter: base.tagName.toLowerCase() === "mrow" && !base.className ? base.firstElementChild ?? base : base,
      primes: el.querySelector(":scope > .mf-prime, :scope > mrow:not([class]) > .mf-prime"),
    };
  }

  /** A long expression scrolls inside its field (the field never wraps); keep the caret in view
   *  after typing at the end of a row, a keypad insert or an arrow key. The page is not scrolled. */
  private scrollToCaret(x: number, room: number) {
    const host = this.host;
    if (!this.focused || host.scrollWidth <= host.clientWidth) return;
    const box = host.getBoundingClientRect();
    const margin = Math.min(room, box.width / 4);
    if (x > box.right - margin) host.scrollLeft += x - (box.right - margin);
    else if (x < box.left + margin) host.scrollLeft -= box.left + margin - x;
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
      this.endDrag();
      host.classList.remove("mf-focused");
      this.render();
      // At rest an expression reads from its beginning.
      host.scrollLeft = 0;
    });
    this.on(host, "scroll", () => this.markCut());
    this.on(input, "compositionstart", () => { this.composing = true; });
    // The text being composed is not in the document yet; show it at the caret meanwhile.
    this.on(input, "compositionupdate", (e) => {
      this.preview = e.data ?? "";
      this.paintComposition();
    });
    this.on(input, "compositionend", () => {
      this.composing = false;
      this.preview = "";
      this.paintComposition();
      this.flushInput();
    });
    // Some on-screen keyboards delete and break lines without a key press that says so.
    this.on(input, "beforeinput", (e) => {
      const init = /^insert(LineBreak|Paragraph)$/.test(e.inputType) ? { key: "Enter" } : DELETIONS[e.inputType];
      if (!init || e.isComposing || this.composing) return;
      e.preventDefault();
      const { altKey, ctrlKey, ...rest } = init;
      this.keyDown(new KeyboardEvent("keydown", { ...rest, altKey: altKey && MAC, ctrlKey: ctrlKey && !MAC, cancelable: true }));
    });
    this.on(input, "input", () => {
      if (!this.composing) this.flushInput();
    });
    this.on(input, "keydown", (e) => this.keyDown(e));
    this.on(input, "paste", (e) => {
      const text = e.clipboardData?.getData("text/plain") ?? "";
      e.preventDefault();
      if (!text || this.config.onPaste?.(text, this)) return;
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
    // A finger is followed by its pointer events, since a touch may be a scroll. A mouse or pen
    // places the caret on `mousedown`: placing it redraws the math, and WebKit sends no
    // `mousedown` for an element that `pointerdown` removed, so it could not be stopped from
    // taking the focus away.
    this.on(host, "pointerdown", (e) => {
      this.touching = e.pointerType === "touch";
      if (this.touching) this.tap = { id: e.pointerId, x: e.clientX, y: e.clientY };
    });
    // A tap may open a keypad or move the row, and the click the browser makes of it would land on
    // whatever is under the finger by then. The listener is on the touched element itself: placing
    // the caret redraws the math, and an element out of the page has no parent to hear its events.
    this.on(host, "touchstart", (start) => {
      this.tapped = false;
      start.target?.addEventListener("touchend", (end) => {
        if (this.tapped && end.cancelable) end.preventDefault();
        this.tapped = false;
      }, { once: true, passive: false });
    }, { passive: true });
    this.on(host, "mousedown", (e) => this.mouseDown(e));
    const move = (e: PointerEvent) => this.pointerMove(e);
    const up = (e: PointerEvent) => this.pointerUp(e);
    const cancel = () => { this.endDrag(); this.tap = null; };
    document.addEventListener("pointermove", move);
    document.addEventListener("pointerup", up);
    document.addEventListener("pointercancel", cancel);
    this.cleanup.push(() => {
      document.removeEventListener("pointermove", move);
      document.removeEventListener("pointerup", up);
      document.removeEventListener("pointercancel", cancel);
      this.endDrag();
    });
    if (typeof ResizeObserver !== "undefined") {
      const observer = new ResizeObserver(() => { if (this.size() !== this.painted) this.paint(); });
      observer.observe(host);
      observer.observe(this.content);
      this.cleanup.push(() => observer.disconnect());
    }
  }

  private flushInput() {
    const text = this.input.value;
    this.input.value = "";
    if (!text) return;
    // One character at a time, so a host's per-key logic sees what a keyboard would send.
    for (const character of text) {
      if (this.destroyed) return;
      if (character === "\n" || character === "\r") this.config.handlers?.enter?.(this);
      else if (this.config.onTypedText) this.config.onTypedText(character, this);
      else this.typedText(character);
    }
  }

  private keyDown(e: KeyboardEvent) {
    // Keys an input method is using are not for the document (WebKit marks the key that ends
    // a composition only with keyCode 229).
    if (e.isComposing || e.keyCode === 229) return;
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
        this.config.handlers?.moved?.(this);
      }
      return;
    }
    if (MAC && e.ctrlKey && !e.metaKey && !e.altKey && e.key in MAC_CONTROL) {
      e.preventDefault();
      this.keystroke(MAC_CONTROL[e.key]);
      return;
    }
    if (MAC && e.metaKey && !e.ctrlKey && !e.altKey && (e.key === "Backspace" || e.key === "Delete")) {
      e.preventDefault();
      this.keystroke(e.key === "Backspace" ? "LineBackspace" : "LineDelete");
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
    if (!name || (e.altKey && name !== "Home" && name !== "End")) return;
    e.preventDefault();
    this.keystroke(name, e);
  }

  /** The caret position nearest a point. From the top row down: the node the point's x falls
   *  in, then whichever of that node's slots is nearest, so a click just off a slot is in it.
   *  `whole` gives the start of the node under the point rather than its nearer side. */
  private position(at: Point, whole = false): { path: string; offset: number } | null {
    const root = this.content.querySelector(".mf-root");
    return root && this.within(root, at, whole);
  }

  private within(row: Element, at: Point, whole: boolean): { path: string; offset: number } {
    const here = (offset: number) => ({ path: row.getAttribute("data-path") ?? "", offset });
    const side = (box: DOMRect, offset: number) => here(!whole && at.x > box.left + box.width / 2 ? offset + 1 : offset);
    let offset = 0;
    for (const { el, n } of this.units(row)) {
      const box = el.getBoundingClientRect();
      if (at.x < box.left) return here(offset);
      if (at.x > box.right) { offset += n; continue; }
      if (!el.classList.contains("mf-group")) return this.inside(row, el, at, whole) ?? side(box, offset);
      // A base with scripts or primes: the nearest of them.
      const { letter, primes } = this.group(el);
      const scripts = Array.from(el.children).filter((c) => c.classList.contains("mf-row"));
      const parts = [letter, ...(primes ? [primes] : []), ...scripts].filter((p) => p.className);
      const part = parts.reduce((best, p) => (distance(p.getBoundingClientRect(), at) < distance(best.getBoundingClientRect(), at) ? p : best));
      if (scripts.includes(part)) return this.within(part, at, whole);
      const own = part.getBoundingClientRect();
      if (part === primes) {
        const total = Number(primes.getAttribute("data-primes"));
        const passed = ((at.x - own.left) / own.width) * total;
        return here(offset + 1 + Math.max(0, Math.min(total, whole ? Math.floor(passed) : Math.round(passed))));
      }
      return this.inside(row, part, at, whole) ?? side(own, offset);
    }
    return here(offset);
  }

  /** The place inside a structure of `row` nearest a point; null for a plain node, and at the
   *  structure's outer edges (the outer half of a bracket or a root sign). */
  private inside(row: Element, el: Element, at: Point, whole: boolean): { path: string; offset: number } | null {
    const slots = Array.from(el.querySelectorAll(".mf-row")).filter((r) => r.parentElement?.closest(".mf-row") === row);
    if (!slots.length) return null;
    const boxes = slots.map((s) => s.getBoundingClientRect());
    const outer = el.getBoundingClientRect();
    const glyph = el.querySelector(":scope > .mf-bigop")?.getBoundingClientRect();
    if (el.classList.contains("mf-frac")) {
      const padding = parseFloat(getComputedStyle(el).paddingLeft) || 0;
      if (at.x < outer.left + padding || at.x > outer.right - padding) return null;
    } else if (!glyph) {
      const left = Math.min(...boxes.map((b) => b.left)), right = Math.max(...boxes.map((b) => b.right));
      if (at.x < (outer.left + left) / 2 || (at.x > right && at.x > (outer.right + right) / 2)) return null;
    }
    // A fraction's slots lie above and below its bar, however short one of them is.
    const level = el.classList.contains("mf-frac");
    const near = boxes.map((b) => distance(b, level ? { x: b.left, y: at.y } : at));
    const least = Math.min(...near);
    if (glyph && distance(glyph, at) <= least) return null;
    return this.within(slots[near.indexOf(least)], at, whole);
  }

  private placeCaret(at: Point, extend: boolean) {
    const place = this.position(at);
    if (place) this.field.setCursor(place.path, place.offset, extend);
    else if (!extend) this.field.moveToEnd();
    this.pointed();
  }

  private selectWord(at: Point) {
    const place = this.position(at, true);
    if (place) this.field.setCursor(place.path, place.offset, false);
    this.field.selectWord();
    this.pointed();
  }

  /** Show what the pointer did, without scrolling what is under it away. */
  private pointed() {
    this.pointing = true;
    this.focus();
    this.render();
    this.pointing = false;
    this.config.handlers?.moved?.(this);
  }

  private mouseDown(e: MouseEvent) {
    if (e.button === 1) return;
    // The text box keeps the focus. A tap's own mouse events come after it was placed.
    e.preventDefault();
    if (this.touching) return;
    const at = { x: e.clientX, y: e.clientY };
    if (e.button === 2 || (MAC && e.ctrlKey)) {
      // A menu is for the selection it is opened on.
      const band = this.field.hasSelection() ? this.content.querySelector(".mf-selection")?.getBoundingClientRect() : null;
      if (band && this.focused && distance(band, at) === 0) return;
      this.placeCaret(at, false);
      return;
    }
    if (e.detail === 2) return this.selectWord(at);
    if (e.detail >= 3) {
      this.focus();
      this.pointing = true;
      this.selectAll();
      this.pointing = false;
      return;
    }
    this.dragging = true;
    this.press = at;
    this.placeCaret(at, e.shiftKey);
  }

  private endDrag() {
    this.dragging = false;
    this.press = null;
    clearInterval(this.dragTimer);
    this.dragTimer = undefined;
  }

  private pointerMove(e: PointerEvent) {
    if (this.tap && e.pointerId === this.tap.id && Math.hypot(e.clientX - this.tap.x, e.clientY - this.tap.y) > TAP_SLOP) this.tap = null;
    if (!this.dragging || e.pointerType === "touch") return;
    // The button came up where the page could not see it.
    if (!(e.buttons & 1)) return this.endDrag();
    const at = { x: e.clientX, y: e.clientY };
    if (this.press && Math.hypot(at.x - this.press.x, at.y - this.press.y) <= DRAG_SLOP) return;
    this.press = null;
    this.drag(at);
    clearInterval(this.dragTimer);
    const box = this.host.getBoundingClientRect();
    this.dragTimer = at.x < box.left || at.x > box.right ? setInterval(() => this.drag(at), 60) : undefined;
  }

  private drag(at: Point) {
    const place = this.position(at);
    const before = this.field.caretState();
    if (!place || !this.field.setCursor(place.path, place.offset, true) || this.field.caretState() === before) return;
    this.pointed();
  }

  private pointerUp(e: PointerEvent) {
    this.endDrag();
    const tap = this.tap;
    this.tap = null;
    if (!tap || e.pointerId !== tap.id) return;
    this.tapped = true;
    const at = { x: e.clientX, y: e.clientY };
    const last = this.lastTap;
    const again = last && e.timeStamp - last.at < DOUBLE_TAP.time && Math.hypot(at.x - last.x, at.y - last.y) < DOUBLE_TAP.distance;
    this.lastTap = again ? null : { ...at, at: e.timeStamp };
    if (again) this.selectWord(at);
    else this.placeCaret(at, false);
  }
}

/** A static rendering of LaTeX, for cells that are not being edited. */
export const renderStatic = (latex: string): string => renderLatex(latex);

/** The LaTeX that typing `text` key by key produces, with the given vocabulary. */
export const latexFromText = (text: string, config: Config): string =>
  latexFromTyping(text, config.autoCommands ?? "", config.autoOperatorNames ?? "", config.breakOutOfScripts ?? "", !!config.scriptsRequireOperand);

/** The LaTeX that pasting `text` into an empty field produces, with the given vocabulary. */
export function latexFromPaste(text: string, config: Config): string {
  const field = new Field();
  configure(field, config);
  field.paste(text);
  const latex = field.latex();
  field.free();
  return latex;
}
