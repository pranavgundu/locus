/** Portable runtime for locus-shader programs. No React, store, or graph dependencies. */
export type ShaderProgram = {
  version: number;
  inputs: number;
  nodes: number;
  prelude: string;
  function: string;
  phases: { tape: number[][] }[];
  constants?: number[];
};
