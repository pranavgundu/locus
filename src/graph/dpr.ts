/** Calls `onChange` whenever devicePixelRatio changes (another monitor, OS scale, browser zoom).
 *  A resolution query only fires once per change, so it is re-armed after each. Returns a cleanup. */
export function watchPixelRatio(onChange: () => void): () => void {
  if (typeof matchMedia !== "function") return () => {};
  let query: MediaQueryList | null = null;
  const listener = () => { onChange(); arm(); };
  const arm = () => {
    query?.removeEventListener("change", listener);
    query = matchMedia(`(resolution: ${window.devicePixelRatio || 1}dppx)`);
    query.addEventListener("change", listener, { once: true });
  };
  arm();
  return () => query?.removeEventListener("change", listener);
}
