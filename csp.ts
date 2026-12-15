// The Content Security Policy for the production web app and the desktop app.
//
// `script-src` is the part that stops injected script from running: only the app's own files,
// and WebAssembly compilation. Styles allow inline rules because the math editor and KaTeX set
// them on elements. Images and connections allow any https address because a graph can hold a
// picture by its web address and the Desmos importer reads desmos.com; blob: and data: cover
// pictures the app makes itself (export, uploads).
const directives = {
  "default-src": ["'self'"],
  "script-src": ["'self'", "'wasm-unsafe-eval'"],
  "style-src": ["'self'", "'unsafe-inline'"],
  "img-src": ["'self'", "data:", "blob:", "https:"],
  "font-src": ["'self'", "data:"],
  "connect-src": ["'self'", "data:", "blob:", "https:"],
  "worker-src": ["'self'", "blob:"],
  "object-src": ["'none'"],
  "base-uri": ["'self'"],
  "form-action": ["'none'"],
};

const write = (extra: Record<string, string[]> = {}) =>
  Object.entries(directives).map(([name, values]) => `${name} ${[...values, ...(extra[name] ?? [])].join(" ")}`).join("; ");

/** The policy for the web build, set in a <meta> tag (GitHub Pages cannot send headers). */
export const webPolicy = write();
/** The desktop app also talks to its host over `ipc:` (see tauri-utils' CSP documentation). */
export const desktopPolicy = write({ "connect-src": ["ipc:", "http://ipc.localhost"] });
