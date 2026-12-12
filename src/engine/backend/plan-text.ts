/** JSON text of prepared plans, produced once per plan object. */
const texts = new WeakMap<object, string>();

/** Remembers the text a plan was received as (or serialized to). */
export function setPlanText(plan: object, text: string) {
  texts.set(plan, text);
}

/** The cached text, without serializing a plan that has none. */
export const cachedPlanText = (plan: object): string | undefined => texts.get(plan);

export function planText(plan: object): string {
  let text = texts.get(plan);
  if (text === undefined) texts.set(plan, (text = JSON.stringify(plan)));
  return text;
}

/** Serializes a request, splicing in a plan's cached text instead of re-stringifying it.
 * Same JSON value as `JSON.stringify(request)`, with `prepared` last. */
export function stringifyRequest(request: Record<string, unknown>): string {
  const plan = request.prepared;
  if (!plan || typeof plan !== "object") return JSON.stringify(request);
  const { prepared: _, ...rest } = request;
  const head = JSON.stringify(rest);
  return head === "{}" ? `{"prepared":${planText(plan)}}` : `${head.slice(0, -1)},"prepared":${planText(plan)}}`;
}

/** A short stable id for a document text: two mixed 32-bit lanes plus the length. Equal texts
 * share it, so workers keep their installed document across re-preparation; it is
 * what goes to the workers instead of the (large) text. */
export function textKey(text: string): string {
  let h1 = 0xdeadbeef, h2 = 0x41c6ce57;
  for (let i = 0; i < text.length; i++) {
    const c = text.charCodeAt(i);
    h1 = Math.imul(h1 ^ c, 2654435761);
    h2 = Math.imul(h2 ^ c, 1597334677);
  }
  h1 = Math.imul(h1 ^ (h1 >>> 16), 2246822507) ^ Math.imul(h2 ^ (h2 >>> 13), 3266489909);
  h2 = Math.imul(h2 ^ (h2 >>> 16), 2246822507) ^ Math.imul(h1 ^ (h1 >>> 13), 3266489909);
  return `${(h2 >>> 0).toString(36)}${(h1 >>> 0).toString(36)}.${text.length.toString(36)}`;
}
