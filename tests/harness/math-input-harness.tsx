/** Standalone test fixture for the preserved MathInput editor. */
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { MathInput, type MathInputHandle } from "../../src/components/MathInput";
import { ready } from "../../src/mathfield";
import "../../src/mathfield/editor.css";

declare global {
  interface Window {
    __locus: { latex: string; events: string[]; handle: MathInputHandle | null };
  }
}

const state = (window.__locus = {
  latex: "",
  events: [] as string[],
  handle: null as MathInputHandle | null,
});

function Harness() {
  const [latex, setLatex] = useState("");
  return (
    <div style={{ padding: 16, maxWidth: 640 }}>
      <MathInput
        value={latex}
        placeholder="y="
        onChange={(value) => {
          state.latex = value;
          setLatex(value);
        }}
        onEnter={() => state.events.push("enter")}
        onDeleteEmpty={() => state.events.push("delete-empty")}
        onMove={(direction) => state.events.push(`move:${direction}`)}
        onFocus={() => state.events.push("focus")}
        onBlur={() => state.events.push("blur")}
        handle={(handle) => {
          state.handle = handle;
        }}
      />
      <div id="latex-readout">{latex}</div>
    </div>
  );
}

ready.then(() => createRoot(document.getElementById("root")!).render(<Harness />));
