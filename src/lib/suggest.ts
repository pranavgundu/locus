/** Did-you-mean: the closest known name to a misspelled one. Pure, so the table of typos in
 *  tests/state/suggest.test.ts is the whole specification. */

/** Edit distance counting an adjacent swap (`sni` for `sin`) as one edit. */
export function distance(a: string, b: string): number {
  const rows: number[][] = [];
  for (let i = 0; i <= a.length; i++) {
    rows.push(new Array(b.length + 1).fill(0));
    rows[i][0] = i;
  }
  for (let j = 0; j <= b.length; j++) rows[0][j] = j;
  for (let i = 1; i <= a.length; i++) {
    for (let j = 1; j <= b.length; j++) {
      const cost = a[i - 1] === b[j - 1] ? 0 : 1;
      rows[i][j] = Math.min(rows[i - 1][j] + 1, rows[i][j - 1] + 1, rows[i - 1][j - 1] + cost);
      if (i > 1 && j > 1 && a[i - 1] === b[j - 2] && a[i - 2] === b[j - 1]) rows[i][j] = Math.min(rows[i][j], rows[i - 2][j - 2] + 1);
    }
  }
  return rows[a.length][b.length];
}

/** How many edits still look like a slip of the fingers: one for short names, more for long ones. */
const allowed = (length: number) => (length <= 4 ? 1 : length <= 7 ? 2 : 3);

/** The candidate closest to `name` (ignoring case), or undefined when nothing is close enough or
 *  the name is a single letter (those are variables, not typos). Earlier candidates win ties, so
 *  callers list the user's own names first. */
export function didYouMean(name: string, candidates: Iterable<string>): string | undefined {
  const lower = name.toLowerCase();
  if (lower.length < 2) return undefined;
  const limit = allowed(lower.length);
  let best: string | undefined, bestDistance = Infinity;
  for (const candidate of candidates) {
    if (candidate === name) return undefined;
    const d = distance(lower, candidate.toLowerCase());
    // A one-letter candidate is a variable; it never explains a longer word.
    if (d <= limit && d < bestDistance && candidate.length > 1) { best = candidate; bestDistance = d; }
  }
  return best;
}
