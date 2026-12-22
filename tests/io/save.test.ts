import { afterEach, expect, test } from "bun:test";
import { saveFile } from "../../src/io/save";
import { saveBeforeClose } from "../../src/io/versions";
import { subscribeNotice } from "../../src/lib/notice";

type Call = [string, unknown, { headers: Record<string, string> } | undefined];
const host = globalThis as { isTauri?: boolean; window?: unknown };
const before = { isTauri: host.isTauri, window: host.window };
afterEach(() => Object.assign(host, before));
const desktop = (answer: (command: string) => unknown) => {
  const calls: Call[] = [];
  host.isTauri = true;
  host.window = { __TAURI_INTERNALS__: { invoke: async (command: string, args: unknown, options: Call[2]) => { calls.push([command, args, options]); return answer(command); } } };
  return calls;
};

test("the desktop app hands the bytes and the name to the host", async () => {
  const calls = desktop(() => true);
  expect(await saveFile(new Blob(["hi"]), "Δ graph.locus")).toBe(true);
  expect(calls).toEqual([["save_file", new Uint8Array([104, 105]), { headers: { name: "%CE%94%20graph.locus" } }]]);
});

test("a failed desktop save is reported, not thrown", async () => {
  desktop(() => { throw new Error("disk full"); });
  const notices: string[] = [];
  const off = subscribeNotice((message) => notices.push(message));
  expect(await saveFile(new Blob(["hi"]), "a.png")).toBe(false);
  off();
  expect(notices).toEqual(["Could not save a.png: disk full"]);
});

test("closing tells the host to go on once the graph is saved", async () => {
  const calls = desktop(() => undefined);
  await saveBeforeClose();
  expect(calls.map(([command]) => command)).toEqual(["finish_close"]);
});
