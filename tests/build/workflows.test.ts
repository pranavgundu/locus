// Mistakes in the workflow files that would let a step pass or be ignored without saying so.
import { expect, test } from "bun:test";
import { readdirSync, readFileSync } from "node:fs";

const directory = new URL("../../.github/workflows/", import.meta.url);
const read = (file: string) => readFileSync(new URL(file, directory), "utf8");

test("a step that pipes a command sets `shell: bash`, so the pipe cannot hide its failure", () => {
  // GitHub's default shell has no pipefail; `shell: bash` turns it on.
  for (const file of readdirSync(directory)) {
    for (const step of read(file).split(/^ {6}- /m).slice(1)) {
      const run = /^ *run:(.*(?:\n {10,}.*|\n)*)/m.exec(step)?.[1] ?? "";
      if (/[^|]\|[^|\n]/.test(run.replace(/^ *#.*$/gm, ""))) expect(`${file}: ${step}`).toContain("shell: bash");
    }
  }
});

test("the release step passes input names that tauri-action has", () => {
  expect(read("release.yml")).not.toContain("includeUpdaterJson");
});
