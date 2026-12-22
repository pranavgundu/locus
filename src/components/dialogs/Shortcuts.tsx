import { useEffect, useState } from "react";
import { Dialog, DialogContent } from "../ui";
import { MAC, SHORTCUTS, keyParts, registerCommand, type ShortcutGroup } from "../../lib/shortcuts";

const GROUPS: ShortcutGroup[] = ["General", "Expressions", "Graph", "Typing math"];

/** Every shortcut, from the same table the keys run from, so the list cannot fall behind. */
export function ShortcutsDialog() {
  const [open, setOpen] = useState(false);
  useEffect(() => registerCommand("help", () => setOpen((o) => !o)), []);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogContent title="Keyboard shortcuts" close command="help" className="[--dialog-top:6dvh] w-[min(760px,calc(100vw-32px))]">
        {/* The height limit is on the outer box: columns inside it would spill sideways instead of scrolling. */}
        <div tabIndex={0} role="group" aria-label="Shortcuts" className="max-h-[72dvh] overflow-y-auto pr-1 outline-none">
        <div className="[column-gap:2rem] min-[720px]:columns-2">
          {GROUPS.map((group) => (
            <section key={group} className="mb-4 break-inside-avoid">
              <h3 className="mb-1.5 text-[0.8125rem] uppercase tracking-wide text-muted">{group}</h3>
              <dl className="text-[0.875rem]">
                {SHORTCUTS.filter((s) => s.group === group).map((s) => (
                  <div key={s.id} className="flex items-baseline justify-between gap-3 border-b border-rule-2 py-1">
                    <dt className="min-w-0">{s.label}</dt>
                    <dd className="flex shrink-0 flex-wrap justify-end gap-1">
                      {(MAC ? s.mac : s.other).map((keys) => (
                        <span key={keys} className="flex gap-0.5">
                          {keyParts(keys).map((part, i) => (
                            <kbd key={i} className="min-w-[1.4em] rounded border border-rule bg-chrome px-1 text-center font-sans text-[0.75rem] text-muted">{part}</kbd>
                          ))}
                        </span>
                      ))}
                    </dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
        </div>
      </DialogContent>
    </Dialog>
  );
}
