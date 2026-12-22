import { useState, useSyncExternalStore, type ReactNode } from "react";
import { flushSync } from "react-dom";
import type { MathAction, MathInputHandle } from "./Input";
import { fields, keypadTarget } from "./fields";
import { pasteTargetIsLive } from "./paste";
import { landscapeLayout, setSystemKeyboard, useSystemKeyboard } from "./mobile";
import { useGraph } from "../state/store";
import { expression, fieldRowId, nextInk } from "../state/model";
import { cn, Icon } from "./ui";
import { AUTO_COMMANDS } from "../lib/words";
import { POLAR_TEMPLATES } from "../lib/polar";

const SHORTCUTS = AUTO_COMMANDS.split(" ").filter((w) => w.length >= 3);
/** A function key inserts its name whole: typed letter by letter it would run into the letters before it (`c` then `dot`)
 *  or be split by a typing shortcut (`intersection` holds `int`). `nthroot` is a shortcut itself and is typed, but
 *  `cross`, a shortcut for ×, is also a function, and its key means the function. */
const insertWhole = (name: string) => name === "cross" || !SHORTCUTS.includes(name);

type Action = MathAction | "enter" | "functions" | "abc" | "main" | "greek" | "shift";
type Key = { label: ReactNode; action: Action; kind?: "num" | "fn" | "op" | "nav" | "dark"; span?: number; gap?: boolean; title?: string };
const t = (text: string, label: ReactNode = text, kind?: Key["kind"]): Key => ({ label, action: { text }, kind });
const l = (latex: string, label: ReactNode, kind?: Key["kind"]): Key => ({ label, action: { latex }, kind });
const v = (name: string) => t(name, <i>{name}</i>);

/** A key that starts a new block (number pad, navigation), set off by a wider gap. */
const g = (k: Key): Key => ({ ...k, gap: true });

/** Desmos' layout: variables and relations, the number pad, then navigation. */
const squared: Key = { label: <><i>a</i><sup>2</sup></>, action: "square", title: "Square" };
const power = { ...t("^", <><i>a</i><sup><i>b</i></sup></>), title: "Exponent" };
const root = t("sqrt", <svg viewBox="0 0 28 20" aria-hidden className="h-[19px] w-[27px] fill-none stroke-current" strokeWidth={1.3} strokeLinejoin="round"><path d="M2 11.5 4.5 10l3.5 7.5L12.5 2H27" /></svg>);
const fraction: Key = { label: "÷", action: "fraction", kind: "op" };
const left: Key = { label: <Icon name="left" className="h-5 w-5" />, action: "left", kind: "nav", title: "Move left" };
const right: Key = { label: <Icon name="right" className="h-5 w-5" />, action: "right", kind: "nav", title: "Move right" };
const erase: Key = { label: <Icon name="back" className="h-5 w-5" />, action: "backspace", kind: "nav", title: "Delete" };
const enter: Key = { label: <Icon name="enter" className="h-5 w-5" />, action: "enter", kind: "dark", title: "New expression" };
const alphabet: Key = { label: "ABC", action: "abc", kind: "fn" };

const MAIN: Key[] = [
  v("x"), v("y"), squared, power,
  g(t("7", "7", "num")), t("8", "8", "num"), t("9", "9", "num"), fraction,
  g({ label: "functions", action: "functions", kind: "fn", span: 2 }),
  t("("), t(")"), t("<"), t(">"),
  g(t("4", "4", "num")), t("5", "5", "num"), t("6", "6", "num"), t("*", "×", "op"),
  g(left), right,
  t("|", "|a|"), t(","), t("<=", "≤"), t(">=", "≥"),
  g(t("1", "1", "num")), t("2", "2", "num"), t("3", "3", "num"), t("-", "−", "op"),
  g({ ...erase, span: 2 }),
  alphabet, root, t("pi", "π"), t("theta", <i>θ</i>),
  g(t("0", "0", "num")), t(".", ".", "num"), t("="), t("+", "+", "op"),
  g({ ...enter, span: 2 }),
];

const TOUCH_MAIN: Key[] = [
  v("x"), v("y"), squared, power, t("("), t(")"), fraction,
  t("7", "7", "num"), t("8", "8", "num"), t("9", "9", "num"), t("*", "×", "op"), t("<"), t(">"), erase,
  t("4", "4", "num"), t("5", "5", "num"), t("6", "6", "num"), t("-", "−", "op"), t("<=", "≤"), t(">=", "≥"), t(","),
  t("1", "1", "num"), t("2", "2", "num"), t("3", "3", "num"), t("+", "+", "op"), root, t("pi", "π"), t("theta", <i>θ</i>),
  v("z"), t("0", "0", "num"), t(".", ".", "num"), t("="), left, right, enter,
];

const LANDSCAPE_MAIN: Key[] = [
  v("x"), v("y"), v("z"), t("("), t(")"), t("7", "7", "num"), t("8", "8", "num"), t("9", "9", "num"), fraction,
  squared, power, t("<"), t(">"), t(","), t("4", "4", "num"), t("5", "5", "num"), t("6", "6", "num"), t("*", "×", "op"),
  root, t("pi", "π"), t("theta", <i>θ</i>), t("<=", "≤"), t(">=", "≥"), t("1", "1", "num"), t("2", "2", "num"), t("3", "3", "num"), t("-", "−", "op"),
  left, right, erase, enter, t("="), t("0", "0", "num"), t(".", ".", "num"), { ...t("+", "+", "op"), span: 2 },
];

function subscribeLandscape(onChange: () => void) {
  landscapeLayout.addEventListener("change", onChange);
  return () => landscapeLayout.removeEventListener("change", onChange);
}

const letters = (row: string, upper: boolean) => row.split("").map((c) => v(upper ? c.toUpperCase() : c));
const GREEK = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa", "lambda", "mu", "nu", "xi", "pi", "rho", "sigma", "tau", "upsilon", "phi", "chi", "psi", "omega"];
const GREEK_GLYPH: Record<string, string> = { alpha: "α", beta: "β", gamma: "γ", delta: "δ", epsilon: "ε", zeta: "ζ", eta: "η", theta: "θ", iota: "ι", kappa: "κ", lambda: "λ", mu: "μ", nu: "ν", xi: "ξ", pi: "π", rho: "ρ", sigma: "σ", tau: "τ", upsilon: "υ", phi: "φ", chi: "χ", psi: "ψ", omega: "ω" };
const UPPER_GREEK: Record<string, string> = { Gamma: "Γ", Delta: "Δ", Theta: "Θ", Lambda: "Λ", Xi: "Ξ", Pi: "Π", Sigma: "Σ", Phi: "Φ", Psi: "Ψ", Omega: "Ω" };

/** The functions panel: Desmos' categories plus Locus' matrix and vector operations. */
const FUNCTIONS: [string, (string | [string, Action])[]][] = [
  ["Trigonometry", ["sin", "cos", "tan", "csc", "sec", "cot"]],
  ["Inverse trig", [["sin⁻¹", { text: "arcsin(" }], ["cos⁻¹", { text: "arccos(" }], ["tan⁻¹", { text: "arctan(" }], ["csc⁻¹", { text: "arccsc(" }], ["sec⁻¹", { text: "arcsec(" }], ["cot⁻¹", { text: "arccot(" }]]],
  ["Hyperbolic", ["sinh", "cosh", "tanh", "csch", "sech", "coth"]],
  ["Calculus", ["exp", "ln", "log", ["d/dx", { latex: "\\frac{d}{dx}" }], ["∫", "integral"], ["∫ f dx", "indefinite-integral"], "antiderivative", ["Σ", { latex: "\\sum_{n=1}^{10}" }], ["Π", { latex: "\\prod_{n=1}^{10}" }], ["f′", { text: "'" }]]],
  ["Statistics", ["mean", "median", "min", "max", "quartile", "quantile", "stdev", "stdevp", "var", "mad", "cov", "corr", "spearman", "stats", "count", "total"]],
  ["Distributions", ["normaldist", "tdist", "chisqdist", "uniformdist", "binomialdist", "poissondist", "geodist", "pdf", "cdf", "inversecdf"]],
  ["Visualizations", ["histogram", "dotplot", "boxplot", "barplot", "qqplot", "residplot", "confband", "predband"]],
  ["Inference", ["ttest", "ztest", "zproptest", "chisqtest", "chisqgof"]],
  ["Lists", ["repeat", "join", "flatten", "sort", "shuffle", "unique", "length", "reverse", "cumsum"]],
  ["Matrices", [["matrix", { text: "matrix" }], "det", "inverse", "transpose", "rref", "ref", "rank", "trace", "adj", "eigenvalues", "eigenvectors", "diag", "identity"]],
  ["Vectors", ["dot", "cross", "speed", "distance", "midpoint"]],
  // The polar formulas are templates: typing the bare name expands it (see polar.ts).
  ["Polar & parametric", ["polar", "polarcoords", ...POLAR_TEMPLATES.map((name): [string, Action] => [name, { text: name }]), "parametricslope", "parametricarea", "arclength"]],
  ["Number theory", ["lcm", "gcd", "mod", "floor", "ceil", "round", "abs", "sign", "nthroot", ["nPr", { text: "npr(" }], ["nCr", { text: "ncr(" }], ["!", { text: "!" }]]],
  ["Geometry", ["polygon", "segment", "circle", "line", "ray", "arc", "angle", "parallel", "perpendicular", "intersection", "area", "perimeter"]],
  ["Colors", ["rgb", "hsv"]],
];

/** Docked keypad. Keys never take focus, so the caret stays in the active row. */
export function Keypad({ mobile }: { mobile: boolean }) {
  const landscape = useSyncExternalStore(subscribeLandscape, () => landscapeLayout.matches);
  const [pad, setPad] = useState<"main" | "abc" | "greek">("main");
  const [upper, setUpper] = useState(false);
  const [functions, setFunctions] = useState(false);
  const [pasteError, setPasteError] = useState(false);
  const doPerform = (handle: MathInputHandle, action: MathAction, focus = true) => {
    const call = typeof action === "object" && "text" in action ? /^([a-z]+)\($/.exec(action.text) : null;
    if (call && insertWhole(call[1])) handle.perform({ call: call[1] }, focus);
    else handle.perform(action, focus);
    if (functions) setFunctions(false);
    if (upper && pad !== "main") setUpper(false);
  };

  const destination = () => {
    const s = useGraph.getState();
    let id: string | undefined = s.active ?? s.selection[s.selection.length - 1];
    let handle = keypadTarget.current ?? (id ? fields.get(id) : undefined);
    if (!handle) {
      id = [...s.rows].reverse().find((r) => r.kind === "expression" && fields.has(r.id))?.id;
      handle = id ? fields.get(id) : undefined;
    }
    return { id, handle };
  };

  const press = (action: Action) => {
    setPasteError(false);
    if (action === "functions") return setFunctions((f) => !f);
    if (action === "abc" || action === "main" || action === "greek") { setPad(action); setUpper(false); return; }
    if (action === "shift") return setUpper((u) => !u);
    const s = useGraph.getState();
    const target = destination();
    const id = target.id;
    let handle = target.handle;
    if (action === "enter") {
      s.insertRow(expression("", nextInk(s.rows)), id ? fieldRowId(id) : null);
      return;
    }
    if (!handle) {
      const row = expression("", nextInk(s.rows));
      flushSync(() => s.insertRow(row, null, false));
      handle = fields.get(row.id);
      handle?.focus();
    }
    if (handle) doPerform(handle, action);
  };

  const abc: Key[] = [
    ...letters("qwertyuiop", upper),
    ...letters("asdfghjkl", upper), t("theta", <i>θ</i>),
    { label: "⇧", action: "shift", kind: upper ? "dark" : "fn" }, ...letters("zxcvbnm", upper),
    { ...erase, span: 2 },
    ...(mobile ? [t("|", "|a|"), t(":")] : [{ label: "123", action: "main", kind: "fn" }, { label: "αβγ", action: "greek", kind: "fn" }] as Key[]), t("_", <><i>a</i><sub>n</sub></>), t("!"), t("~", "∼"),
    t(" ", "space", "nav"), t("'", "′"), t("[", "[ ]"), t("{", "{ }"),
    enter,
  ];
  const greekKeys = upper ? Object.keys(UPPER_GREEK) : GREEK;
  const greek: Key[] = [
    // Inserted as commands, not typed names: `gamma` and `chi` are deliberately not typing shortcuts (see words.ts).
    ...greekKeys.map((g) => l(`\\${g}`, <i>{upper ? UPPER_GREEK[g] : GREEK_GLYPH[g]}</i>)),
    { label: "⇧", action: "shift", kind: upper ? "dark" : "fn" },
    ...(mobile ? [left, right] : [{ label: "123", action: "main", kind: "fn" }, alphabet] as Key[]),
    erase,
  ];
  const paste = async () => {
    setPasteError(false);
    const { handle } = destination();
    try {
      const text = await navigator.clipboard.readText();
      if (text.trim() && pasteTargetIsLive(handle, fields.values(), keypadTarget.current)) {
        doPerform(handle!, { paste: text }, false);
      }
    } catch {
      setPasteError(true);
    }
  };

  const systemKeyboard = useSystemKeyboard();
  /** Flip the switch, then reopen the focused editor so its text box takes the new `inputMode`. */
  const toggleKeyboard = () => {
    const target = keypadTarget.current;
    setSystemKeyboard(!systemKeyboard);
    const focused = document.activeElement;
    // Commit the blur before refocusing, so the editor sees a real focus change (and stays in the gesture).
    if (focused instanceof HTMLElement && focused.closest("[data-math-editor]")) flushSync(() => focused.blur());
    target?.focus(false);
  };

  const touchMain = mobile && pad === "main";
  const keys = touchMain ? (landscape ? LANDSCAPE_MAIN : TOUCH_MAIN) : pad === "main" ? MAIN : pad === "abc" ? abc : greek;
  const cols = touchMain ? (landscape ? 9 : 7) : pad === "greek" ? 9 : 10;
  const dismiss = () => {
    const focused = document.activeElement;
    if (mobile && focused instanceof HTMLElement && focused.closest("[data-math-editor]")) focused.blur();
    useGraph.getState().toggleKeypad();
  };

  return (
    <div className="graph-keypad relative col-span-full border-t border-rule bg-chrome" role="region" aria-label="Math keypad" onMouseDown={(e) => e.preventDefault()}>
      {mobile && <div className="keypad-toolbar">
        <div className="keypad-tabs" role="group" aria-label="Keypad layout">
          {([["main", "123"], ["abc", "ABC"], ["greek", "αβγ"]] as const).map(([value, label]) =>
            <button key={value} aria-pressed={!functions && pad === value} onClick={() => { setFunctions(false); press(value); }}>{label}</button>
          )}
          <button aria-pressed={functions} onClick={() => press("functions")}><Icon name="fx" /><span>Functions</span></button>
        </div>
        <div className="flex items-center">
          <button aria-label="System keyboard" aria-pressed={systemKeyboard} title="Use the system keyboard, for other languages and input methods" onClick={toggleKeyboard}>⌨</button>
          <button aria-label="Paste LaTeX" onClick={paste}><Icon name="paste" /></button>
          <button className="keypad-done" onClick={dismiss}>Done</button>
        </div>
      </div>}
      {pasteError && <div role="status" className="keypad-status">Could not read the clipboard.</div>}
      {functions && (
        <div className="keypad-functions paper-scroll absolute inset-x-0 bottom-full max-h-[340px] overflow-y-auto border-t border-rule bg-chrome px-5 pb-3 pt-2 shadow-tray">
          <div className="mx-auto grid max-w-[1080px] grid-cols-[repeat(auto-fill,minmax(250px,1fr))] gap-x-6 gap-y-2">
            {FUNCTIONS.map(([group, names]) => (
              <section key={group}>
                <div className="mb-1 text-[12.5px] italic text-muted">{group}</div>
                <div className="flex flex-wrap gap-1">
                  {names.map((n) => {
                    const [label, action] = typeof n === "string" ? [n, { text: `${n}(` } as Action] : n;
                    return (
                      <button key={label} onClick={() => press(action)}
                        className="keypad-function min-w-[52px] rounded-[5px] border border-rule bg-paper px-2 py-1 text-[14px] shadow-[0_1px_0_var(--rule)] hover:bg-hover active:translate-y-px">{label}</button>
                    );
                  })}
                </div>
              </section>
            ))}
          </div>
        </div>
      )}
      {!mobile && <button aria-label="Hide keypad" title="Hide keypad" onClick={dismiss}
        className="absolute left-3 top-3 grid h-8 w-10 place-items-center rounded-md text-muted hover:bg-hover hover:text-text">
        <Icon name="chevron" className="h-5 w-5" />
      </button>}
      {(!mobile || !functions) && <div className="keypad-keys mx-auto grid h-[214px] max-w-[1080px] gap-1.5 px-4 py-3" data-pad={pad} style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` }}>
        {keys.map((k, i) => (
          <button key={i} title={k.title} aria-label={typeof k.label === "string" ? k.label : k.title} onClick={() => press(k.action)}
            style={{ gridColumn: k.span ? `span ${k.span}` : undefined }}
            className={cn(
              "grid min-w-0 place-items-center rounded-md border border-rule text-[18px] shadow-[0_1px_0_var(--rule)] active:translate-y-px",
              k.kind === "num" ? "bg-graph" : k.kind === "dark" ? "border-text bg-text text-paper" : k.kind === "fn" ? "bg-paper text-[14px] text-muted hover:text-text" : k.kind === "nav" ? "bg-paper text-muted hover:text-text" : "bg-paper",
              k.kind !== "dark" && "hover:bg-hover",
              k.action === "functions" && functions && "border-text text-text",
              k.gap && "ml-3",
            )}>
            {/* One inline run: the key itself is a grid, which would stack a label's parts. */}
            <span className="whitespace-nowrap">{k.label}</span>
          </button>
        ))}
      </div>}
    </div>
  );
}
