import { invoke, isTauri } from "@tauri-apps/api/core";
import { postNotice } from "../lib/notice";
import { openGraphData } from "./files";

/** Desktop only: graph files the OS opened with the app (double-click on a `.locus`, "Open
 *  with", a drop on the icon). The host (src-tauri/src/lib.rs) queues their paths and returns the
 *  text once; macOS also emits `locus://opened` when a file arrives while the app is running. */
export function startOpenedGraphs() {
  if (!isTauri()) return;
  // The window leaves file drops to the page (`dragDropEnabled`), so one outside the list must
  // not navigate away from the app to show the file.
  const keep = (e: DragEvent) => { if (e.dataTransfer?.types.includes("Files")) e.preventDefault(); };
  window.addEventListener("dragover", keep);
  window.addEventListener("drop", keep);
  const collect = async () => {
    let results: ({ Ok: string } | { Err: string })[];
    try { results = await invoke("take_opened_graphs"); } catch { return; }
    for (const result of results) {
      if ("Err" in result) { postNotice(`Could not open the file: ${result.Err}`); continue; }
      let parsed: unknown;
      try { parsed = JSON.parse(result.Ok); } catch { parsed = null; }
      if (!openGraphData(parsed)) postNotice("That file is not a Locus graph.");
    }
  };
  void collect();
  void import("@tauri-apps/api/event").then(({ listen }) => listen("locus://opened", () => void collect()));
}
