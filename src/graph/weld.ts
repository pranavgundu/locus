/** Vertex welding for triangle soups. */
export type WeldedMesh = {
  positions: Float32Array;
  normals: Float32Array;
  colors: Float32Array | null;
  /** Triangle corners as indices into the welded vertices. */
  indices: Uint16Array | Uint32Array;
};

const words = (a: Float32Array) => new Uint32Array(a.buffer, a.byteOffset, a.length);

/**
 * Merges vertices whose position, normal and color are bit-for-bit identical. Flat-shaded
 * faces keep their own normals because vertices that differ in any attribute stay apart,
 * so drawing the indexed mesh gives the same picture as the triangle soup. Returns null
 * when nothing merges (an index buffer would only add memory).
 */
export function weldMesh(positions: Float32Array, normals: Float32Array, colors: Float32Array | null): WeldedMesh | null {
  const n = Math.floor(positions.length / 3);
  const channels = colors?.length === n * 4 ? 4 : 3;
  if (n < 3 || normals.length < n * 3 || (colors && colors.length !== n * channels)) return null;
  const pw = words(positions), nw = words(normals), cw = colors ? words(colors) : null;
  let size = 16;
  while (size < n * 2) size <<= 1;
  const mask = size - 1, table = new Int32Array(size).fill(-1);
  const remap = new Uint32Array(n), first: number[] = [];
  for (let v = 0; v < n; v++) {
    const o = v * 3;
    let h = 0x811c9dc5;
    for (let k = 0; k < 3; k++) {
      h = Math.imul(h ^ pw[o + k], 0x01000193); h ^= h >>> 15;
      h = Math.imul(h ^ nw[o + k], 0x01000193); h ^= h >>> 15;
    }
    if (cw) for (let k = 0; k < channels; k++) {
      h = Math.imul(h ^ cw[v * channels + k], 0x01000193); h ^= h >>> 15;
    }
    let slot = h & mask, id = -1;
    for (;;) {
      const u = table[slot];
      if (u < 0) break;
      const q = first[u] * 3;
      if (pw[q] === pw[o] && pw[q + 1] === pw[o + 1] && pw[q + 2] === pw[o + 2]
        && nw[q] === nw[o] && nw[q + 1] === nw[o + 1] && nw[q + 2] === nw[o + 2]) {
        let equal = true;
        if (cw) for (let k = 0; k < channels; k++) equal &&= cw[first[u] * channels + k] === cw[v * channels + k];
        if (equal) { id = u; break; }
      }
      slot = (slot + 1) & mask;
    }
    if (id < 0) { id = first.length; first.push(v); table[slot] = id; }
    remap[v] = id;
  }
  const unique = first.length;
  if (unique >= n) return null;
  const pick = (src: Float32Array, stride = 3) => {
    const out = new Float32Array(unique * stride);
    for (let i = 0; i < unique; i++) for (let k = 0; k < stride; k++) out[i * stride + k] = src[first[i] * stride + k];
    return out;
  };
  const indices = unique <= 65536 ? new Uint16Array(n) : new Uint32Array(n);
  for (let v = 0; v < n; v++) indices[v] = remap[v];
  return { positions: pick(positions), normals: pick(normals), colors: colors ? pick(colors, channels) : null, indices };
}
