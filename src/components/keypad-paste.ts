/** A clipboard read may outlive the editor that initiated it. Keep that destination,
 *  but do not perform the paste if the editor has since been unmounted. */
export function pasteTargetIsLive<T>(
  captured: T | null | undefined,
  registered: Iterable<T>,
  pinned: T | null,
): captured is T {
  if (!captured) return false;
  if (pinned === captured) return true;
  for (const handle of registered) if (handle === captured) return true;
  return false;
}
