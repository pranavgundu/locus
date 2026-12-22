import { useGraph } from "../../state/store";
import { usesTouchKeypad } from "../mobile";
import { Dialog, DialogClose, DialogContent } from "../ui";

/** Start over, with the caret in the empty row (on a phone that would bring up the keypad over the graph). */
function clear() {
  useGraph.getState().clearAll();
  if (!usesTouchKeypad()) useGraph.getState().focusRow(useGraph.getState().rows[0].id);
}

export function ClearDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="New graph" description="This removes every expression and resets the title, settings, view, and mode. Undo brings it all back.">
        <div className="mt-3 flex justify-end gap-2">
          <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Cancel</DialogClose>
          <button onClick={() => { clear(); onOpenChange(false); }} className="rounded bg-text px-3 py-1 text-paper">New graph</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
