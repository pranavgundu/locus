# Locus Guide

The user guide runs on Astro and Starlight. Edit pages in `site/src/content/docs/`. The guide uses the calculator's example catalogue and the math editor's WASM typesetter.

From the repository root:

```sh
bun install
bun install --cwd site
bun run wasm:mathfield
bun run site:dev        # http://localhost:4321/guide/
bun run site:build      # writes dist/guide/
```

Use `bun run build` for the combined calculator and guide build; see the [repository README](../README.md) for prerequisites.
