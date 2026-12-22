// Release scaffolding that cannot run offline: keep its files well formed and consistent with the
// app (the `.locus.json` extension the file writer uses, the host command the page calls).
import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { GRAPH_FILE_EXTENSION } from "../../src/io/files";

const text = (path: string) => readFileSync(new URL(`../../${path}`, import.meta.url), "utf8");
const json = (path: string) => JSON.parse(text(path));

describe("desktop release scaffolding", () => {
  test("the graph file extension is associated with the app", () => {
    const [association] = json("src-tauri/tauri.conf.json").bundle.fileAssociations;
    expect(association.ext.map((e: string) => `.${e}`)).toContain(GRAPH_FILE_EXTENSION);
  });
  test("graph files have a one-part extension, which Windows needs, and older ones stay associated", () => {
    const conf = json("src-tauri/tauri.conf.json");
    expect(GRAPH_FILE_EXTENSION.lastIndexOf(".")).toBe(0);
    expect(conf.bundle.fileAssociations[0].ext).toContain("locus.json");
    // Without this Tauri takes file drops itself, and dropping a CSV on the list does nothing.
    expect(conf.app.windows[0].dragDropEnabled).toBe(false);
  });
  test("the host command the page invokes exists and is registered", () => {
    const host = text("src-tauri/src/lib.rs");
    expect(text("src/io/opened.ts")).toContain('"take_opened_graphs"');
    expect(host).toMatch(/fn take_opened_graphs/);
    expect(host).toMatch(/generate_handler!\[[^\]]*take_opened_graphs/);
  });
  test("saving and closing go through registered host commands", () => {
    const registered = text("src-tauri/src/lib.rs").match(/generate_handler!\[[^\]]*/)![0];
    for (const [file, command] of [["src/io/save.ts", "save_file"], ["src/io/versions.ts", "finish_close"]]) {
      expect(text(file)).toContain(`"${command}"`);
      expect(registered).toContain(`::${command}`);
    }
  });
  test("the updater scaffold is opt-in and still has its placeholder key", () => {
    expect(json("src-tauri/tauri.conf.json").plugins).toBeUndefined();
    expect(json("src-tauri/tauri.conf.json").bundle.createUpdaterArtifacts).toBeUndefined();
    const updater = json("src-tauri/updater.conf.json");
    expect(updater.bundle.createUpdaterArtifacts).toBe(true);
    expect(updater.plugins.updater.pubkey).toStartWith("REPLACE_");
  });
  test("the release workflow is labelled untested and never hard-codes secrets", () => {
    const workflow = text(".github/workflows/release.yml");
    expect(workflow).toContain("UNTESTED");
    expect(workflow).not.toMatch(/(PASSWORD|KEY|CERTIFICATE):\s+[^$\s]/);
  });
});

describe("size budget", () => {
  test("every entry has a baseline and a margin", () => {
    const budget = json("scripts/check/size.json");
    for (const entry of [...budget.files, ...budget.totals]) {
      expect(entry.bytes).toBeGreaterThan(0);
      expect(entry.margin).toBeGreaterThan(0);
      expect(entry.margin).toBeLessThan(0.25);
      expect(() => new RegExp(entry.match)).not.toThrow();
    }
  });
});
