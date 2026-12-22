import { engine } from "./backend";
import type { Value } from "../lib/types";
import { useGraph } from "../state/store";
import { graphSizeVariables } from "./scene";
import { buildDocument } from "./document";
import type { ExpressionRow } from "../state/model";

/** `a\to a+1` (or several, comma-separated): an action row, run on click as in Desmos. */
export const isAction = (latex: string) => /\\to(?![a-zA-Z])|->|→/.test(latex);

const NAME = /^([A-Za-z](?:_\{?[A-Za-z0-9]+\}?)?|\\[a-zA-Z]+(?:_\{?[A-Za-z0-9]+\}?)?)\s*=/;
const IDENTIFIER = /^[A-Za-z_][A-Za-z0-9_]*$/;

/** An action row may be named, `I=a\to a+2`, so a clickable point or another action can call it as `I`. */
export function actionParts(latex: string): { name: string | null; body: string } {
  const text = latex.trim(), m = NAME.exec(text);
  return m && isAction(text.slice(m[0].length)) ? { name: m[1], body: text.slice(m[0].length) } : { name: null, body: text };
}

// A command name converts with spacing around it (`\theta_{c}` is " theta_c"); a
// name is compared without it.
const toSource = (latex: string) => engine<string>({ operation: "latex_source", latex }).then((source) => source.trim());

/**
 * Run action source (`a->a+2`, or the name of an action row such as `I`): evaluate
 * its right-hand sides against the current values of every definition, then
 * write each result back into its defining row. One undo step, unless `undoable` is false
 * (a ticker's repeated steps are playback, like a playing slider).
 */
let actionQueue: Promise<void> = Promise.resolve();
export function runSource(source: string, undoable = true, current = () => true) {
  return enqueue(() => executeAction(source, undoable, current));
}

function enqueue(action: () => Promise<void>) {
  const job = actionQueue.then(action);
  actionQueue = job.catch(() => {});
  return job;
}

async function executeAction(source: string, undoable: boolean, current: () => boolean) {
  if (!current()) return;
  const { rows, settings, mode, graphSize } = useGraph.getState();
  const doc = buildDocument(rows, { decimalComma: settings.decimalComma });
  const definitions: Record<string, { parameters: string[]; body: string }> = Object.create(null);
  const targets = new Map<string, { row: ExpressionRow; latex: string }>();
  const names = await Promise.all(rows.map(async row => {
    if (row.kind !== "expression") return null;
    const { name, body } = actionParts(row.latex);
    const latex = name ?? (!isAction(row.latex) ? NAME.exec(row.latex.trim())?.[1] : undefined);
    if (!latex) return null;
    const id = await toSource(latex).catch(() => null);
    if (!id || !IDENTIFIER.test(id)) return null;
    return { id, row, latex, body: name ? await toSource(body).catch(() => null) : null, named: !!name };
  }));
  for (const entry of names) {
    if (!entry) continue;
    if (entry.body) definitions[entry.id] = { parameters: [], body: entry.body };
    if (!entry.named) targets.set(entry.id, entry);
  }
  const updates = await engine<Record<string, Value>>({
    operation: "action_source", source, environment: { definitions },
    notebook: {
      expressions: doc.expressions, regressions: doc.regressions,
      variables: graphSizeVariables(graphSize),
      three_d: mode === "3d", angle_mode: settings.angleMode, complex_mode: settings.complex,
    },
  });
  if (!current()) return;
  const serialized = new Map(Object.entries(updates).map(([name, value]) => {
    const target = targets.get(name);
    if (!target) throw new Error(`No editable definition for ${name}`);
    return [target.row.id, { ...target, next: `${target.latex}=${actionValue(value)}` }];
  }));
  const live = useGraph.getState();
  if (live.settings !== settings || [...serialized.values()].some(({ row }) => !live.rows.includes(row))) {
    throw new Error("An action definition changed while the action was running.");
  }
  const apply = (change: (s: { rows: typeof rows }) => { rows: typeof rows }) =>
    undoable ? useGraph.getState().commit(change) : useGraph.setState((s) => change(s));
  apply((s) => ({
    rows: s.rows.map((r) => {
      const hit = serialized.get(r.id);
      if (!hit || r.kind !== "expression") return r;
      return { ...r, latex: hit.next, matrix: undefined, matrixAfter: undefined };
    }),
  }));
}

export async function runAction(row: ExpressionRow) {
  const body = actionParts(row.latex).body;
  await enqueue(async () => executeAction(await toSource(body), true, () => true));
}

/** A clickable point's handler is plain text: an action name (`I`) or an action (`a->a+2`). */
export async function runClick(handler: string) {
  const source = handler.trim();
  await enqueue(async () => executeAction(source.includes("\\") ? await toSource(source) : source, true, () => true));
}

function actionValue(value: Value): string {
  if (value.type === "number" && typeof value.value === "number" && Number.isFinite(value.value)) {
    return Object.is(value.value, -0) ? "-0" : String(value.value);
  }
  if (value.type === "number" && (value.value === "Infinity" || value.value === "-Infinity")) {
    return value.value === "Infinity" ? "\\infty" : "-\\infty";
  }
  if (value.type === "list" && Array.isArray(value.value)) return `\\left[${(value.value as Value[]).map(actionValue).join(",")}\\right]`;
  if ((value.type === "point" || value.type === "point3") && Array.isArray(value.value)) return `(${(value.value as number[]).map((n) => actionValue({type: "number", value:n})).join(",")})`;
  throw new Error(`Unsupported action assignment type: ${value.type}`);
}
