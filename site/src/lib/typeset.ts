// Draws example rows with the calculator's own typesetter (crates/mathfield), at build time,
// so the guide shows each row exactly as the editor does without loading WebAssembly.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import process from 'node:process';
import { initSync, renderLatex } from '../../../src/mathfield/pkg/mathfield_wasm.js';

let ready = false;

/** The editor's HTML for `latex`, or null when the editor has not been built (`bun run wasm:mathfield`). */
export function typeset(latex: string): string | null {
	if (!ready) {
		// Astro runs from site/; the editor's WebAssembly sits in the app's source tree.
		const file = resolve(process.cwd(), '../src/mathfield/pkg/mathfield_wasm_bg.wasm');
		initSync({ module: readFileSync(file) });
		ready = true;
	}
	try {
		return renderLatex(latex);
	} catch {
		return null;
	}
}
