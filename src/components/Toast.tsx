import { useEffect, useRef, useState } from "react";
import { subscribeNotice } from "../lib/notice";
import { Icon } from "./ui";

/** Long enough to read: a few seconds, more for a long message. */
const readingTime = (text: string) => Math.min(14_000, Math.max(4000, text.length * 75));

/** The app's one place for passing messages (an export finished, a link could not be opened). It floats over
 *  the graph, so it is there in presentation mode too and never pushes the toolbar's buttons about. */
export function Toast() {
  const [notice, setNotice] = useState<{ text: string; id: number } | null>(null);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const hold = () => clearTimeout(timer.current);
  const release = (text: string) => { hold(); timer.current = setTimeout(() => setNotice(null), readingTime(text)); };
  useEffect(() => {
    const off = subscribeNotice((text) => { setNotice((last) => ({ text, id: (last?.id ?? 0) + 1 })); release(text); });
    return () => { off(); hold(); };
  }, []);
  if (!notice) return null;
  return (
    <div key={notice.id} role="alert" data-toast onPointerEnter={hold} onPointerLeave={() => release(notice.text)}
      className="locus-toast flex items-center gap-2 rounded-lg border border-rule bg-paper py-1.5 pl-3 pr-1.5 text-[0.875rem] shadow-pop">
      <span className="min-w-0 max-h-[30vh] overflow-y-auto break-words py-0.5">{notice.text}</span>
      <button aria-label="Dismiss message" onClick={() => setNotice(null)} className="grid h-6 w-6 shrink-0 place-items-center rounded text-muted hover:bg-hover hover:text-text pointer-coarse:h-10 pointer-coarse:w-10">
        <Icon name="close" className="h-4 w-4" />
      </button>
    </div>
  );
}
