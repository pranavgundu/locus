import { afterEach, expect, test } from "bun:test";
import { saveGraphFile } from "../../src/io/files";
import { shareFragment } from "../../src/io/share";
import { subscribeNotice } from "../../src/lib/notice";
import { useGraph } from "../../src/state/store";

const initial = useGraph.getState();
afterEach(() => { useGraph.setState(initial); });

test("oversized documents warn before issuing an unreadable link or file", async () => {
  const note = (size: number) => useGraph.setState({ rows: [{ id: "n", kind: "note", text: "a".repeat(size * 1024 * 1024) }] });
  note(9);
  expect(await shareFragment()).toHaveProperty("error");
  note(129);
  let message = "";
  const off = subscribeNotice(text => { message = text; });
  try { saveGraphFile(); } finally { off(); }
  expect(message).toContain("128 MB");
});
