/** A message for the toolbar from code that runs before it exists (a share link that could not be
 *  opened at startup). The latest message waits until the toolbar subscribes. */
let pending: string | null = null;
let listener: ((message: string) => void) | null = null;

export function postNotice(message: string) {
  if (listener) listener(message);
  else pending = message;
}

/** Show messages with `show`, starting with one that is waiting. Returns the unsubscribe function. */
export function subscribeNotice(show: (message: string) => void): () => void {
  listener = show;
  if (pending !== null) { const message = pending; pending = null; show(message); }
  return () => { if (listener === show) listener = null; };
}
