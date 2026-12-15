import { expect, test } from "bun:test";
import { basename } from "node:path";
import { fileURLToPath } from "node:url";

test("source, test, script and documentation filenames use one word", () => {
  const files = new Bun.Glob("**/*.{rs,ts,tsx,js,mjs,py,css,html,astro,md,mdx}");
  const violations: string[] = [];
  for (const dir of ["crates", "src", "src-tauri/src", "tests", "scripts", "docs", "site/src"]) {
    for (const file of files.scanSync({ cwd: fileURLToPath(new URL(`../${dir}/`, import.meta.url)) })) {
      const path = `${dir}/${file}`.replaceAll("\\", "/");
      if (/^src\/(wasm|wasm-simd|mathfield\/pkg)\//.test(path)) continue;
      // Test, declaration and framework suffixes describe the file type.
      const word = basename(file).replace(/(?:\.(?:test|d|config))?\.[^.]+$/, "");
      if (!/^(?:[A-Z]?[a-z0-9]+|[A-Z0-9]+)$/.test(word)) violations.push(path);
    }
  }
  expect(violations).toEqual([]);
});
