import { useEffect, useRef, useState } from "react";
import { Icon, IconButton, Menu, MenuContent, MenuItem, MenuTrigger } from "../ui";
import { useGraph } from "../../state/store";
import { newTable } from "../../lib/table";
import { expression, newId, newImage, nextInk, type Row } from "../../state/model";
import { imageSource } from "../../io/schema";
import { importDataFile } from "../../io/tabular";
import { registerCommand, withKeys } from "../../lib/shortcuts";

export function AddRow() {
  const hasTicker = useGraph((s) => s.settings.ticker !== null);
  const add = (row: Row) => {
    const s = useGraph.getState();
    s.insertRow(row);
  };
  // The open menu keeps focus until it closes, so a row picked from it is focused then.
  const picked = useRef<string | null>(null);
  const pick = (row: Row) => { add(row); picked.current = row.id; };
  const rows = () => useGraph.getState().rows;
  const picker = useRef<HTMLInputElement>(null);
  useEffect(() => registerCommand("add-image", () => picker.current?.click()), []);
  const dataPicker = useRef<HTMLInputElement>(null);
  const [imageError, setImageError] = useState<string | null>(null);
  const pickImage = async (file: File | undefined) => {
    if (!file) return;
    try {
      const { src, aspect } = await loadImage(file);
      setImageError(null);
      add(newImage(src, file.name.replace(/\.[^.]+$/, "") || "Image", aspect));
    } catch (e) {
      setImageError(e instanceof Error ? e.message : String(e));
    }
  };
  return (
    <div className="expression-add-area">
      <div className="expression-add flex items-center border-b border-rule-2">
        <input ref={picker} type="file" accept="image/*" hidden aria-hidden
          onChange={(e) => { void pickImage(e.target.files?.[0]); e.target.value = ""; }} />
        <input ref={dataPicker} type="file" accept=".csv,.tsv,.txt,text/csv,text/tab-separated-values" hidden aria-hidden data-testid="data-file"
          onChange={(e) => { const f = e.target.files?.[0]; if (f) void importDataFile(f); e.target.value = ""; }} />
        <button className="expression-add-primary flex-1 py-3 pl-[52px] text-left text-[15px] italic text-muted hover:text-text"
          title={withKeys("Add expression", "add-expression")}
          onClick={() => add(expression("", nextInk(rows())))}><Icon name="plus" className="expression-add-icon hidden" />Add expression</button>
        <Menu>
          <MenuTrigger asChild><IconButton label="Add an expression, note, folder, table, image or ticker" className="mr-2"><Icon name="chevron" /></IconButton></MenuTrigger>
          <MenuContent align="end" onCloseAutoFocus={(e) => { if (picked.current) { e.preventDefault(); useGraph.getState().focusRow(picked.current); picked.current = null; } }}>
            <MenuItem onSelect={() => pick(expression("", nextInk(rows())))}>Expression</MenuItem>
            <MenuItem onSelect={() => pick({ id: newId(), kind: "note", text: "" })}>Note</MenuItem>
            <MenuItem onSelect={() => pick({ id: newId(), kind: "folder", title: "Folder", collapsed: false, hidden: false })}>Folder</MenuItem>
            <MenuItem onSelect={() => pick(newTable(rows()))}>Table</MenuItem>
            <MenuItem onSelect={() => dataPicker.current?.click()}>Import CSV or TSV</MenuItem>
            <MenuItem onSelect={() => picker.current?.click()}>Image</MenuItem>
            <MenuItem disabled={hasTicker}
              onSelect={() => { if (useGraph.getState().settings.ticker === null) useGraph.getState().setSettings({ ticker: "" }); }}>Ticker</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {imageError && <div role="alert" className="border-b border-rule-2 px-3 py-1.5 pl-[52px] text-[13px] italic text-accent">{imageError}</div>}
    </div>
  );
}

/** Longest side kept for a placed picture. Graph images are saved inside the document
 *  (autosave and files), so a phone photo is scaled down to a size that still looks sharp
 *  on a large high-density screen. */
const MAX_IMAGE_SIDE = 2048;

/** Read a picture as a `data:` URL, scaling down very large bitmaps. */
async function loadImage(file: File): Promise<{ src: string; aspect: number }> {
  if (!file.type.startsWith("image/")) throw new Error(`${file.name} is not an image.`);
  const original = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(`Could not read ${file.name}.`));
    reader.readAsDataURL(file);
  });
  const img = new Image();
  img.src = original;
  await img.decode().catch(() => { throw new Error(`Could not open ${file.name} as an image.`); });
  const { naturalWidth: w, naturalHeight: h } = img;
  if (!w || !h) throw new Error(`Could not read the dimensions of ${file.name}.`);
  const scale = Math.min(1, MAX_IMAGE_SIDE / Math.max(w, h));
  // Vector images stay as they are; they are small and stay sharp at any size.
  if (imageSource(original) && (scale === 1 || file.type === "image/svg+xml")) return { src: original, aspect: h / w };
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(w * scale));
  canvas.height = Math.max(1, Math.round(h * scale));
  canvas.getContext("2d")!.drawImage(img, 0, 0, canvas.width, canvas.height);
  // JPEG for photos; PNG keeps transparency for everything else.
  const src = file.type === "image/jpeg" ? canvas.toDataURL("image/jpeg", 0.9) : canvas.toDataURL("image/png");
  return { src, aspect: h / w };
}
