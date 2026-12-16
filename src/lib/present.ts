/** Flags an app link can carry, in the query (`?play=1`) or after a share link's graph in its
 *  fragment (`#g=...&play=1`):
 *    play=1     start every slider playing once the graph has opened
 *    present=1  open in presentation mode (the graph alone; see src/state/present.ts)
 *  An embed ignores them: it has no list to play from and keeps nothing. */
export type Launch = { play: boolean; present: boolean };

const on = (value: string | null) => value !== null && value !== "0" && value !== "false";

/** The flags in an address's query and fragment. */
export function parseLaunch(search: string, hash: string): Launch {
  const query = new URLSearchParams(search);
  // `#g=...&play=1` and `#play=1`: the fragment is read like a query string.
  const fragment = new URLSearchParams(hash.replace(/^#/, ""));
  const flag = (name: string) => on(query.get(name)) || on(fragment.get(name));
  return { play: flag("play"), present: flag("present") };
}
