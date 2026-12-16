import { describe, expect, test } from "bun:test";
import { call } from "./engine";
import { requiredArgs, signatureArgs, searchFunctions, type FunctionInfo } from "../../src/lib/catalog";
import { didYouMean } from "../../src/lib/suggest";

const catalog: FunctionInfo[] = call({ operation: "catalog" });

describe("the engine's function catalog", () => {
  test("lists each function once with a signature that starts with its name", () => {
    expect(catalog.length).toBeGreaterThan(150);
    expect(new Set(catalog.map((f) => f.name)).size).toBe(catalog.length);
    for (const f of catalog) {
      expect(f.signature.startsWith(`${f.name}(`)).toBe(true);
      expect(f.description.length).toBeGreaterThan(8);
      expect(requiredArgs(f.signature)).toBeLessThanOrEqual(signatureArgs(f.signature).length);
    }
  });

  test("search and did-you-mean work on the real list", () => {
    expect(searchFunctions("root", catalog).map((f) => f.name)).toContain("sqrt");
    expect(searchFunctions("atan", catalog)[0].name).toBe("atan");
    const names = catalog.map((f) => f.name);
    expect(didYouMean("sinn", names)).toBe("sin");
    expect(didYouMean("lenght", names)).toBe("length");
    expect(didYouMean("normaldst", names)).toBe("normaldist");
    expect(didYouMean("histogam", names)).toBe("histogram");
  });
});
