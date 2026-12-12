import type { EngineRequest } from "./protocol";
import { pool } from "./runtime";

export async function browserMatrix(request: EngineRequest, signal?: AbortSignal): Promise<unknown> {
  const a = request.matrix as number[][];
  const action = request.action as { type: string; other?: number[][] };
  const b = action?.other;
  const rectangular = (m: unknown): m is number[][] =>
    Array.isArray(m) &&
    m.length > 0 &&
    m.length <= 256 &&
    Array.isArray(m[0]) &&
    m[0].length > 0 &&
    m[0].length <= 256 &&
    m.every(
      (row) =>
        Array.isArray(row) &&
        row.length === m[0].length &&
        row.every((n) => typeof n === "number" && Number.isFinite(n)),
    );
  if (
    action?.type !== "multiply" ||
    !rectangular(a) ||
    !rectangular(b) ||
    a[0].length !== b.length ||
    a.length * a[0].length * b[0].length < 1_000_000
  )
    return pool.run({ action: "execute", request }, 1, signal);
  const concurrency = Math.min(pool.limit, a.length);
  const chunk = Math.ceil(a.length / concurrency);
  const jobs = Array.from({ length: Math.ceil(a.length / chunk) }, (_, i) =>
    pool.run<number[][]>(
      {
        action: "execute",
        request: { ...request, matrix: a.slice(i * chunk, (i + 1) * chunk) },
      },
      concurrency,
      signal,
    ),
  );
  return (await Promise.all(jobs)).flat();
}
