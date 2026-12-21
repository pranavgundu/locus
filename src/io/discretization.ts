import { expression, newId, type Row } from "../state/model";

/** The Desmos 2D Discretization template implements its own 3D renderer in graph rows.
 * Import its input as native 3D geometry instead of executing the matrix/ticker renderer.
 * Only recognize the template's own input folder and the supported equation headings. */
export function discretizationRows(items: readonly Record<string, unknown>[]): Row[] | undefined {
  if (!items.some(item => item.type === "text" && typeof item.text === "string"
    && item.text.normalize("NFKC").includes("3D Discretization")
    && item.text.includes("Implicit Space-Curve Reconstruction"))) return;
  const folder = items.find(item => item.type === "folder" && typeof item.title === "string"
    && item.title.normalize("NFKC").trim() === "Equation Inputs");
  if (!folder || typeof folder.id !== "string") return;
  const input = items.filter(item => item.folderId === folder.id);
  let kind = "";
  const active: { kind: string; source: string }[] = [];
  const alternatives: string[] = [];
  let color: string | undefined;
  for (const item of input) {
    if (item.type === "text" && typeof item.text === "string") {
      const heading = item.text.normalize("NFKC").trim();
      if (heading.endsWith(":")) kind = heading.toLowerCase();
    }
    if (item.type !== "expression" || typeof item.latex !== "string") continue;
    const source = item.latex.trim();
    if (source.startsWith("#")) alternatives.push(source);
    if (/^f\s*=/.test(source)) active.push({ kind, source: source.replace(/^f\s*=\s*/, "") });
    if (source.startsWith(String.raw`G_{raphColor}\left(x,y,z\right)=`)) color = source;
  }
  if (active.length !== 1) return;
  const [{ kind: domain, source }] = active;
  // The template supplies these coordinate aliases outside the input folder. Inline their
  // saved definitions: they depend on each sampled point, not on calculator scalar values.
  const aliases = new Map<string, string>();
  for (const item of items) {
    if (item.type !== "expression" || typeof item.latex !== "string") continue;
    const definition = /^\s*(R(?:_\{s\})?|\\alpha|\\phi)\s*=\s*(.+)$/s.exec(item.latex);
    if (definition) aliases.set(definition[1], definition[2]);
  }
  let remaining = 32_768;
  const inline = (text: string, stack: readonly string[] = []): string => text.replace(
    /\\[A-Za-z]+|[A-Za-z](?:_\{[A-Za-z0-9]+\}|_[A-Za-z0-9])?/g,
    name => {
      const definition = aliases.get(name);
      if (!definition) return name;
      if (remaining < definition.length || stack.includes(name)) { remaining = -1; return name; }
      remaining -= definition.length;
      return `\\left(${inline(definition, [...stack, name])}\\right)`;
    },
  );
  let latex: string;
  if (domain === "implicit isosurface zero set:" && !source.startsWith(String.raw`\begin{`)) {
    latex = `0=${inline(source)}`;
  } else if (domain === "implicit space curve:") {
    const matrix = /^\\begin\{bmatrix\}([\s\S]+)\\end\{bmatrix\}$/.exec(source);
    const pair = matrix?.[1].split(String.raw`\\`);
    if (pair?.length !== 2 || pair.some(part => !part.trim())) return;
    latex = String.raw`0=\left(${inline(pair[0])}\right)\left\{${inline(pair[1])}=0\right\}`;
  } else {
    return;
  }
  if (remaining < 0) return;
  const rows: Row[] = [
    { id: newId(), kind: "note", text: "Imported the active implicit Discretization equation into Locus’s native 3D renderer. The original Desmos renderer, controls, and ticker were not imported." },
    expression(latex, "prussian", color ? { colorField: String.raw`\operatorname{rgb}\left(G_{raphColor}\left(x,y,z\right)\right)` } : {}),
  ];
  if (color) rows.push(expression(color, "prussian", { hidden: true }));
  if (alternatives.length) {
    const id = newId();
    rows.push({ id, kind: "folder", title: "Inactive Desmos input formulas", hidden: false, collapsed: true });
    rows.push(...alternatives.map(text => ({ id: newId(), kind: "note" as const, text, folder: id })));
  }
  return rows;
}
