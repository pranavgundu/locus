# Native piecewise and matrix nodes in the editor (assessment, not built)

Status: assessed, deliberately not built. Revisit only if users report piecewise typing as a real pain.

## What exists

- `crates/mathfield/src/model.rs` has no grid-like node. A piecewise definition is a brace `Delim`
  holding ordinary text: `\left\{x<0:-x,x\ge0:x\right\}`. This is Desmos' own spelling, and the
  engine (`crates/core`) reads exactly that form. The engine does not read `\begin{cases}`;
  the editor's LaTeX reader turns a pasted one into the brace form (`crates/mathfield/src/latex.rs`).
- Matrices are a separate grid component (`src/components/expressions`), opened by typing
  `matrix` or `#24` (`Input.tsx`, `onMatrix`). Each cell is its own `MathInput`.

## Why a `cases` node is not a small slice

1. The node would have to write the same brace-and-colon LaTeX the engine already reads, so it adds
   no capability the engine lacks; it is a pure editing convenience.
2. It touches every match on `Node` in `model.rs`, `editor.rs` (movement, deletion, selection,
   speech, fraction/script operand rules), `html.rs` (rendering a two-column grid in MathML, with the
   caret and selection band measured from it) and `latex.rs` (reading `\begin{cases}`, writing the
   brace form back). Row-and-column movement (Up/Down between rows, Tab between cells) is new
   behaviour that every one of those paths has to respect, and the selection model
   (`Selection { path, start, end }`) addresses a run in one row, not a rectangle.
3. Copying out of a grid and pasting it into Desmos or the engine must still produce the one-line
   brace form, so a lossy flattening step is needed on both sides anyway.

## If it is built later

Smallest honest slice: `Node::Cases { rows: Vec<(Row, Row)> }` with two slots per row
(condition, value); `slot_count`/`slot`/`slot_mut` by row-major index so existing Left/Right
movement and Tab (`move_to_next_blank`) walk it in reading order with no new movement code;
Up/Down by `slot ± 2`; Enter inside the last value adds a row. Write as the brace form, read
both `\begin{cases}` and the brace form back into it. Test: round trip, Tab order, add/remove row,
flattening on copy.
