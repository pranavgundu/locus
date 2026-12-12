/**
 * Memo of per-row derived data keyed by the identity of the row's source object, valid while the
 * row's style is shallow-equal and the theme epoch is unchanged (colours resolve theme variables,
 * so a theme change must invalidate everything built from them).
 */
export const shallowEqual = (a: object, b: object) => {
  const x = a as Record<string, unknown>, y = b as Record<string, unknown>, keys = Object.keys(x);
  return a === b || (keys.length === Object.keys(y).length && keys.every((k) => x[k] === y[k]));
};

export class RowMemo<V> {
  private memo = new WeakMap<object, { style: object; epoch: number; value: V }>();
  epoch = 0;
  /** Invalidates every entry, e.g. after a theme change. */
  invalidate() { this.epoch++; }
  get(source: object, style: object, build: () => V): V {
    const hit = this.memo.get(source);
    if (hit && hit.epoch === this.epoch && shallowEqual(hit.style, style)) return hit.value;
    const value = build();
    this.memo.set(source, { style, epoch: this.epoch, value });
    return value;
  }
}
