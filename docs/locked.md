# Locked and teacher links: design note

Status: not built. A locked flag in the share fragment is not small, and a small version would mislead.

## What was asked

A read-only / locked flag carried in the share fragment (`#g=<version>.<data>` in `src/io/share.ts`), so a teacher can hand out a graph students can explore but not edit.

## Why it is not a small change

- **Enforcement is a UI-wide change.** The flag would have to gate `useGraph.commit` and every path that mutates outside it (typing in `MathInput`, table cells, sliders' bounds, drag points on a table, the ticker, drag-to-reorder, shortcuts in `src/lib/commands.ts`, paste, undo/redo, import). Gating only `commit` makes inputs look editable and silently drop keystrokes, which is worse than no lock.
- **Sliders and the view must stay live.** A student should still move sliders, pan, zoom and press play. Sliders write their value into the row's `latex` through the same `updateRow` path as editing, so the gate needs a notion of "value change allowed, structure change not". That is a policy decision about each row kind, not a boolean.
- **It is advice, not security.** The graph and the flag are both in a link anyone can read and rewrite (`atob` plus a changed bit). The most it can do is stop accidents. Say so in the UI if it is built.
- **Autosave interaction.** Opening a locked link must not overwrite the student's own autosaved graph, and "Save a copy" must unlock. Both touch `src/io/autosave.ts` and `files.ts`.

## A smaller shape if it is wanted later

1. Fragment: `#g=1.<data>&lock=1` (a second parameter; `readShareFragment` already rejects anything that is not exactly `g=...`, so it needs a small parser change and a test for each form).
2. Store: `locked: boolean` set only by the share loader, never saved. `commit` ignores structural changes while locked but lets `updateRow` through for slider rows (`kind: "expression"` whose latex is `name=number`), and view/camera changes are not `commit`s already.
3. UI: one banner ("Locked by the sender. Save a copy to edit.") with a button that clears `locked`; inputs get `readOnly`/`aria-readonly`; the add row, table add-column and row handles are hidden.
4. Tests: a locked store rejects `insertRow`, `removeRows` and `updateRow` on a note, accepts a slider value change, and "Save a copy" clears the flag.

Estimated at a day of work plus a pass over every component that mutates, so it was left out here.
