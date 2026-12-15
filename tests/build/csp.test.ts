// The content security policy: one source (csp.ts), the desktop copy in tauri.conf.json must match it,
// and the policy must keep script from anywhere but the app's own files.
import { describe, expect, test } from "bun:test";
import { desktopPolicy, webPolicy } from "../../csp";

const parse = (policy: string) => new Map(policy.split("; ").map((d) => { const [name, ...values] = d.split(" "); return [name, values]; }));

describe("content security policy", () => {
  test("script comes only from the app and WebAssembly", () => {
    const scripts = parse(webPolicy).get("script-src")!;
    expect(scripts).toEqual(["'self'", "'wasm-unsafe-eval'"]);
    expect(parse(webPolicy).get("object-src")).toEqual(["'none'"]);
  });
  test("the desktop policy is the web policy plus the host's IPC", async () => {
    const web = parse(webPolicy), desktop = parse(desktopPolicy);
    for (const [name, values] of web) {
      const extra = desktop.get(name)!.filter((v) => !values.includes(v));
      expect(desktop.get(name)!.filter((v) => values.includes(v))).toEqual(values);
      if (name !== "connect-src") expect(extra).toEqual([]);
    }
    expect(desktop.get("connect-src")).toContain("ipc:");
    const conf = JSON.parse(await Bun.file(new URL("../../src-tauri/tauri.conf.json", import.meta.url)).text());
    expect(conf.app.security.csp).toBe(desktopPolicy);
  });
});
