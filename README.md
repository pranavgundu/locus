<p align="center"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/banner-dark.png">
  <source media="(prefers-color-scheme: light)" srcset="docs/banner.png">
  <img src="docs/banner-dark.png" alt="Locus: a graphing calculator for the web and the desktop" width="100%">
</picture></p>

Locus is a graphing calculator for 2D and 3D that accepts Desmos-style input. It runs in the browser and as a desktop app. A Rust engine does the math; a React and WebGL2 frontend draws it.

- [User guide](site/src/content/docs/) (published beside the calculator at `guide/`, and behind the **?** button in the toolbar)
- [Engine reference](docs/HELP.md): syntax, the JSON API, numerical limits
- [Contributing locally](#test): test and lint commands

## Run it

Needs [Bun](https://bun.sh), [Node.js](https://nodejs.org/) for build and check tooling, Rust with the `wasm32-unknown-unknown` target, and [wasm-pack](https://rustwasm.github.io/wasm-pack/).

```sh
bun install && bun install --cwd site
bun run wasm            # engine (rerun after changes under crates/core)
bun run wasm:mathfield  # math editor
bun run dev             # http://localhost:1420
bun run tauri dev       # desktop app
bun run site:dev        # the guide, http://localhost:4321/guide/
```

## Layout

| Path | |
| --- | --- |
| `crates/core` | The engine: parsing, evaluation, calculus, statistics, graph sampling |
| `crates/wasm` | The engine for the browser |
| `crates/mathfield`, `crates/mathfield-wasm` | The math editor |
| `crates/shader` | Scalar expression to GLSL compiler |
| `src-tauri` | Desktop host |
| `src` | The app: `components`, `graph` (renderers), `engine`, `state`, `io`, `mathfield`, `guide` (the example graphs) |
| `site` | The user guide, an Astro Starlight site built into `dist/guide/` (`bun run site:dev`) |
| `docs` | Reference and design notes |
| `tests` | Bun tests by subsystem and browser fixtures in `harness` |
| `scripts` | Browser checks, benchmarks and maintenance tools |

Use one descriptive word per filename, including tests. Put context in the directory, as in `src/components/expressions/Slider.tsx` and `tests/state/playback.test.ts`. Split unrelated responsibilities into separate files. Keep standard suffixes such as `.test.ts` and `.d.ts`.

## Test

```sh
bun run test:all
```

Rebuilds both WASM packages, then runs the Rust, frontend, WASM and browser checks. Install the browser once with `bunx playwright install chromium`.

For quicker checks, run `bun run test:clippy` (non-desktop Rust, with warnings treated as errors) or `bun run typecheck` (app and build tooling; requires generated WASM bindings).
