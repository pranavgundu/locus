// The user guide (guide.html): a static page that shares the app's palette and fonts.
import "../index.css";
import "./guide.css";
import { EXAMPLES, GROUPS, type Example, type ExampleRow } from "./examples";

// Follow the theme chosen in the calculator, including changes made there while this tab is open.
const KEY = "locus:theme";
function applyTheme() {
  let theme: string | null = null;
  try { theme = localStorage.getItem(KEY); } catch { /* storage unavailable: follow the system */ }
  if (theme === "light" || theme === "dark") document.documentElement.dataset.theme = theme;
  else delete document.documentElement.dataset.theme;
}
applyTheme();
addEventListener("storage", (e) => { if (e.key === KEY) applyTheme(); });

// Highlight the contents entry for the section being read: the last one whose top has scrolled past the bar.
const links = [...document.querySelectorAll<HTMLAnchorElement>(".toc a")];
const sections = links.map((a) => document.getElementById(a.hash.slice(1))!);
function markCurrent() {
  const atEnd = innerHeight + scrollY >= document.documentElement.scrollHeight - 2;
  let current = atEnd ? sections.length - 1 : 0;
  if (!atEnd) sections.forEach((s, i) => { if (s.getBoundingClientRect().top < 120) current = i; });
  links.forEach((a, i) => a.classList.toggle("current", i === current));
}
addEventListener("scroll", markCurrent, { passive: true });
markCurrent();

// Example cards, built from the same list the calculator opens with `?example=<id>`: the
// gallery by group, and each guide section's own examples where it has a `data-examples` slot.
const gallery = document.querySelector<HTMLElement>("[data-gallery]");
if (gallery) for (const group of GROUPS) {
  gallery.append(el("h3", { textContent: group }));
  gallery.append(cards(EXAMPLES.filter((e) => e.group === group), "gallery"));
}
for (const slot of document.querySelectorAll<HTMLElement>("[data-examples]")) {
  const examples = EXAMPLES.filter((e) => e.section === slot.dataset.examples);
  if (examples.length) slot.append(el("h3", { textContent: "Try it" }), cards(examples, "gallery compact"));
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: (Node | string)[]) {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children);
  return node;
}

// Typed bounds such as `2\pi b` read as 2πb.
function plain(latex: string) {
  return latex.replace(/\\pi/g, "π").replace(/\s+/g, "");
}
function number(v: number) {
  return Math.abs(v - 2 * Math.PI) < 1e-4 ? "2π" : Math.abs(v - 4 * Math.PI) < 1e-4 ? "4π" : String(v);
}

function cards(examples: Example[], className: string) {
  const grid = el("div", { className });
  for (const example of examples) {
    const href = `./?example=${example.id}`;
    const shot = el("a", { className: "shot", href, target: "_blank", rel: "noopener", title: `Open “${example.title}” in the calculator` });
    for (const theme of ["light", "dark"]) {
      shot.append(el("img", { className: theme, src: `gallery/${example.id}-${theme}.webp`, alt: `${example.title}, as drawn by Locus`, loading: "lazy", width: 1280, height: 800 }));
    }
    const steps = expressionList(example.rows);
    grid.append(el("article", { className: "example", id: `example-${example.id}` },
      shot,
      el("h4", {}, el("a", { href, target: "_blank", rel: "noopener", textContent: example.title }), example.mode === "3d" ? el("span", { className: "badge", textContent: "3D" }) : ""),
      el("p", { textContent: example.about }),
      el("details", { ontoggle: (e: Event) => { if ((e.target as HTMLDetailsElement).open) void typeset(steps); } },
        el("summary", { textContent: "The expressions" }), steps)));
  }
  return grid;
}

/** The rows in order, with what the style menu or slider needs beside each; folders nest. */
function expressionList(rows: ExampleRow[]) {
  const list = el("ol");
  for (const row of rows) {
    if ("note" in row) list.append(el("li", {}, el("span", { className: "muted", textContent: "Note: " }), row.note));
    else if ("rows" in row) list.append(el("li", {}, el("span", { className: "muted", textContent: "Folder: " }), row.folderTitle, expressionList(row.rows)));
    else if ("table" in row) list.append(el("li", {}, `A table with columns ${row.table.map((c) => c.latex.replace(/_\{(\w+)\}/, "$1")).join(" and ")} (the example has the data).`));
    else {
      const notes: string[] = [];
      if (row.slider) notes.push(`slider ${number(row.slider.min)} to ${number(row.slider.max)}`);
      if (row.domain) notes.push(`bounds ${plain(row.domain.min)} ≤ t ≤ ${plain(row.domain.max)}`);
      if (row.surfaceDomain) notes.push(`bounds ${plain(row.surfaceDomain.u.min)} ≤ u ≤ ${plain(row.surfaceDomain.u.max)}, ${plain(row.surfaceDomain.v.min)} ≤ v ≤ ${plain(row.surfaceDomain.v.max)}`);
      if (row.matrix) notes.push(`a ${row.matrix.rows}×${row.matrix.cols} grid: ${row.matrix.cells.map((r) => r.join(", ")).join("; ")}`);
      if (row.colorField) notes.push(`Color field ${row.colorField}`);
      if (row.contours) notes.push(`${row.contours} contours`);
      if (row.verticalContours) notes.push(`${row.verticalContours} vertical lines`);
      if (row.label) notes.push(`label ${row.label}`);
      if (row.click) notes.push(`On click ${row.click}`);
      if (row.lineStyle && row.lineStyle !== "solid") notes.push(row.lineStyle);
      if (row.hideLines) notes.push("lines off");
      if (row.noSlider) notes.push("kept as a constant");
      const math = el("code", { textContent: row.show ?? row.latex });
      math.dataset.latex = row.latex;
      list.append(el("li", {}, math, ...(notes.length ? [" ", el("span", { className: "muted", textContent: notes.join("; ") })] : [])));
    }
  }
  return list;
}

/** Draws each row as the calculator's editor shows it. The editor loads the first time a list
 *  is opened; until then, or if it fails to load, the rows stay as plain text. */
let typesetter: Promise<(latex: string) => string> | null = null;
async function typeset(list: HTMLElement) {
  const pending = [...list.querySelectorAll<HTMLElement>("code[data-latex]")];
  if (!pending.length) return;
  typesetter ??= import("../mathfield").then(async ({ renderStatic, ready }) => {
    await ready;
    return (latex: string) => renderStatic(latex);
  });
  let render: (latex: string) => string;
  try { render = await typesetter; } catch { typesetter = null; return; }
  for (const code of pending) {
    const math = document.createElement("span");
    math.className = "mf-field typeset";
    math.setAttribute("role", "img");
    math.setAttribute("aria-label", code.textContent ?? "");
    math.title = code.textContent ?? "";
    const block = Object.assign(document.createElement("span"), { className: "mf-content" });
    block.innerHTML = render(code.dataset.latex!);
    math.append(block);
    code.replaceWith(math);
  }
}
