/** How the page was opened as an embed: `?embed` shows only the graph, `?embed=list` also the expression
 *  list (when there is room), and `theme=light` or `theme=dark` fixes the colours. Null for the app. */
export type EmbedMode = { list: boolean; theme: "light" | "dark" | null };

export function parseEmbed(search: string): EmbedMode | null {
  const params = new URLSearchParams(search);
  if (!params.has("embed")) return null;
  const theme = params.get("theme");
  return { list: params.get("embed") === "list", theme: theme === "light" || theme === "dark" ? theme : null };
}

/** Set once at startup from the address: an embed never changes into the app or back. */
export const EMBED: EmbedMode | null = typeof location === "undefined" ? null : parseEmbed(location.search);
