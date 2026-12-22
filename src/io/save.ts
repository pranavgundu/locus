import { invoke, isTauri } from "@tauri-apps/api/core";
import { postNotice } from "../lib/notice";

/** Give the person a file: a download in the browser, a save dialog in the desktop app, whose
 *  webview drops `<a download>` clicks (see `save_file` in src-tauri/src/save.rs). False if they
 *  cancelled or the write failed, which is reported here. */
export async function saveFile(blob: Blob, name: string): Promise<boolean> {
  if (!isTauri()) {
    // No await before the click: browsers only download during the gesture that asked.
    const url = URL.createObjectURL(blob);
    const link = Object.assign(document.createElement("a"), { href: url, download: name });
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 10_000);
    return true;
  }
  try {
    return await invoke<boolean>("save_file", new Uint8Array(await blob.arrayBuffer()), { headers: { name: encodeURIComponent(name) } });
  } catch (e) {
    postNotice(`Could not save ${name}: ${e instanceof Error ? e.message : String(e)}`);
    return false;
  }
}
