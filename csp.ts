// The Content Security Policy for the production web app and the desktop app.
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
