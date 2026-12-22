import { invoke, isTauri } from "@tauri-apps/api/core";
import { postNotice } from "../lib/notice";
import { openGraphText, openedNote } from "./files";

/** Desktop only: graph files the OS opened with the app (double-click on a `.locus`, "Open
 *  with", a drop on the icon). The host (src-tauri/src/lib.rs) queues their paths and returns the
 *  text once; macOS also emits `locus://opened` when a file arrives while the app is running. */
export function startOpenedGraphs() {
  if (!isTauri()) return;
  const collect = async () => {
    let results: ({ Ok: string } | { Err: string })[];
    try { results = await invoke("take_opened_graphs"); } catch { return; }
    for (const result of results) {
      if ("Err" in result) { postNotice(`Could not open the file: ${result.Err}`); continue; }
      const opened = openGraphText(result.Ok, ".locus");
      const note = "error" in opened ? opened.error : await openedNote(opened);
      if (note) postNotice(note);
    }
  };
  void collect();
  void import("@tauri-apps/api/event").then(({ listen }) => listen("locus://opened", () => void collect()));
}
