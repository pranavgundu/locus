import { engine } from "./backend";
import { normalizeNumericSymbols } from "../lib/expr";
import type { Value } from "../lib/types";
import type { GraphSettings } from "../state/model";

/** Use the calculator's arithmetic for numeric settings as well as notebook rows. */
export async function evaluateNumericInput(
  text: string,
  settings: Pick<GraphSettings, "angleMode" | "complex">,
  scope: Record<string, number> = {},
  signal?: AbortSignal,
): Promise<number | null> {
  try {
    const sourceOf = async (text: string) => /[\\]|_\{/.test(text)
      ? engine<string>({ operation: "latex_source", latex: text }, signal)
      : text;
    const source = await sourceOf(normalizeNumericSymbols(text));
    const variables = Object.fromEntries(await Promise.all(Object.entries(scope).map(async ([name, value]) => [
      await sourceOf(name), { type: "number", value },
    ])));
    const result = await engine<Value>({
      operation: "evaluate", source,
      context: { angle_mode: settings.angleMode, complex_mode: settings.complex, variables },
    }, signal);
    return result.type === "number" && typeof result.value === "number" && Number.isFinite(result.value) ? result.value : null;
  } catch {
    signal?.throwIfAborted();
    return null;
  }
}
