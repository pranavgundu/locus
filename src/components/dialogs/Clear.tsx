import { useGraph } from "../../state/store";
import { Dialog, DialogClose, DialogContent } from "../ui";

export function ClearDialog({ open, onOpenChange }: { open: boolean; onOpenChange: (o: boolean) => void }) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent title="New graph" description="This removes every expression and resets the title, settings, view, and mode. Undo brings it all back.">
        <div className="mt-3 flex justify-end gap-2">
          <DialogClose className="rounded border border-rule px-3 py-1 hover:bg-hover">Cancel</DialogClose>
          <button onClick={() => { useGraph.getState().clearAll(); onOpenChange(false); }} className="rounded bg-text px-3 py-1 text-paper">New graph</button>
        </div>
      </DialogContent>
    </Dialog>
  );
}
