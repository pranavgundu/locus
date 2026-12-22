import { useEffect, useRef, useState } from "react";
import { Icon, IconButton, Menu, MenuContent, MenuItem, MenuTrigger } from "../ui";
import { fields } from "../fields";
import { useGraph } from "../../state/store";
import { newTable } from "../../lib/table";
import { expression, newId, nextInk, type Row } from "../../state/model";
import { addPicture } from "../../io/picture";
import { importDataFile } from "../../io/tabular";
import { registerCommand, withKeys } from "../../lib/shortcuts";
import { currentRowId } from "../../lib/commands";

export function AddRow() {
  const hasTicker = useGraph((s) => s.settings.ticker !== null);
  const add = (row: Row) => useGraph.getState().insertRow(row);
  // The open menu keeps focus until it closes, so what was picked from it is focused then.
  const picked = useRef<(() => void) | null>(null);
  const pick = (row: Row) => { add(row); picked.current = () => useGraph.getState().focusRow(row.id); };
  const pickTicker = () => {
    if (useGraph.getState().settings.ticker === null) useGraph.getState().setSettings({ ticker: "" });
    // The ticker sits above the rows, out of sight from the end of a long list.
    picked.current = () => {
      document.querySelector(".expression-scroll")?.scrollTo({ top: 0 });
      fields.get("ticker")?.focus(true);
    };
  };
  const rows = () => useGraph.getState().rows;
  const picker = useRef<HTMLInputElement>(null);
  // The shortcut adds after the current row, as the other new-row keys do; the file dialog takes the focus away first.
  const imageAfter = useRef<string | null>(null);
  useEffect(() => registerCommand("add-image", () => { imageAfter.current = currentRowId() ?? null; picker.current?.click(); }), []);
  const dataPicker = useRef<HTMLInputElement>(null);
  const [imageError, setImageError] = useState<string | null>(null);
  const pickImage = async (file: File | undefined) => {
    const after = imageAfter.current;
    imageAfter.current = null;
    if (!file) return;
    try {
      await addPicture(file, after);
      setImageError(null);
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
        <button className="expression-add-primary flex-1 py-3 pl-[52px] text-left text-[0.9375rem] italic text-muted hover:text-text"
          title={withKeys("Add expression", "add-expression")}
          onClick={() => add(expression("", nextInk(rows())))}><Icon name="plus" className="expression-add-icon hidden" />Add expression</button>
        <Menu>
          <MenuTrigger asChild><IconButton label="Add an expression, note, folder, table, image or ticker" className="mr-2"><Icon name="chevron" /></IconButton></MenuTrigger>
          <MenuContent align="end" onCloseAutoFocus={(e) => { if (picked.current) { e.preventDefault(); picked.current(); picked.current = null; } }}>
            <MenuItem onSelect={() => pick(expression("", nextInk(rows())))}>Expression</MenuItem>
            <MenuItem onSelect={() => pick({ id: newId(), kind: "note", text: "" })}>Note</MenuItem>
            <MenuItem onSelect={() => pick({ id: newId(), kind: "folder", title: "Folder", collapsed: false, hidden: false })}>Folder</MenuItem>
            <MenuItem onSelect={() => pick(newTable(rows()))}>Table</MenuItem>
            <MenuItem onSelect={() => dataPicker.current?.click()}>Import CSV or TSV</MenuItem>
            <MenuItem onSelect={() => { imageAfter.current = null; picker.current?.click(); }}>Image</MenuItem>
            <MenuItem disabled={hasTicker} onSelect={pickTicker}>Ticker</MenuItem>
          </MenuContent>
        </Menu>
      </div>
      {imageError && <div role="alert" className="border-b border-rule-2 px-3 py-1.5 pl-[52px] text-[0.8125rem] italic text-accent">{imageError}</div>}
    </div>
  );
}
