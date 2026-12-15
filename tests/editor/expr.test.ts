import { describe, expect, test } from "bun:test";
import { evaluateExpression as ev, missingBaseCase } from "../../src/lib/expr";

test.each([
  ["1+2*3", 7], ["(1+2)*3", 9], ["-2^2", -4], ["2^-1", 0.5], ["10/4", 2.5], ["−3", -3],
  ["2pi", 2 * Math.PI], ["π/2", Math.PI / 2], ["3(1+1)", 6], ["2e", 2 * Math.E], ["1e-3", 0.001],
  ["sqrt(16)+abs(-1)", 5], ["|-3|", 3], ["2x", 10],
])("%s", (text, value) => expect(ev(text, { x: 5 })).toBeCloseTo(value));

test.each(["", "  ", "1+", "(1", "1)", "foo", "1/0", "0/0", "sqrt", "1 2 +"])("rejects %j", (text) => expect(ev(text)).toBeNull());

describe("recursion base case", () => {
  test("offered under a recursive definition with no base case", () => {
    expect(missingBaseCase("f\\left(n\\right)=f\\left(n-1\\right)+2", [])).toBe("f\\left(1\\right)=1");
    expect(missingBaseCase("f\\left(n\\right)=f\\left(n-1\\right)+2", ["f\\left(1\\right)=3"])).toBeNull();
    expect(missingBaseCase("f\\left(x\\right)=x^{2}", [])).toBeNull();
    expect(missingBaseCase("g\\left(n\\right)=\\left\\{n=1:1,n=2:1,g\\left(n-1\\right)+g\\left(n-2\\right)\\right\\}", [])).toBeNull();
  });
});
