import type { MathInputHandle } from "./MathInput";

/** The active math editor can also be a ticker, table header, or image field. */
export const keypadTarget: { current: MathInputHandle | null } = { current: null };

/** Live editor handles by row id, for focus moves and the keypad. */
export const fields = new Map<string, MathInputHandle>();

export const registerField = (id: string) => (handle: MathInputHandle | null) => {
  if (handle) fields.set(id, handle);
  else fields.delete(id);
};

/** Fonts arrived (or fell back): the editor measures glyph boxes again, now that they are known. */
export const reflowAll = () => fields.forEach((handle) => handle.reflow?.());
