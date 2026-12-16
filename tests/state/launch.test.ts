import { beforeEach, expect, test } from "bun:test";
import { parseLaunch } from "../../src/lib/present";
import { applyLaunch, playAllSliders } from "../../src/state/launch";
import { isPresenting, setPresenting } from "../../src/state/present";
import { readShareFragment, shareFragment } from "../../src/io/share";
import { DEFAULT_SETTINGS, expression } from "../../src/state/model";
import { useGraph } from "../../src/state/store";

test("the play and present flags are read from the query and from the fragment", () => {
  const none = { play: false, present: false };
  expect(parseLaunch("", "")).toEqual(none);
  expect(parseLaunch("?play=1", "")).toEqual({ play: true, present: false });
  expect(parseLaunch("?play", "")).toEqual({ play: true, present: false });
  expect(parseLaunch("?play=true&present=1", "")).toEqual({ play: true, present: true });
  expect(parseLaunch("?play=0", "")).toEqual(none);
  expect(parseLaunch("?play=false&example=x", "")).toEqual(none);
  expect(parseLaunch("", "#play=1")).toEqual({ play: true, present: false });
  expect(parseLaunch("", "#g=1.AAAA&play=1&present=1")).toEqual({ play: true, present: true });
  expect(parseLaunch("?theme=dark", "#g=1.AAAA")).toEqual(none);
});

test("a share link with flags after the graph still opens that graph", async () => {
  useGraph.setState({ rows: [expression("y=a x", "ink"), expression("a=2", "ink")] });
  const made = await shareFragment();
  if ("error" in made) throw new Error(made.error);
  for (const tail of ["", "&play=1", "&play=1&present=1", "&play"]) {
    const result = await readShareFragment(`#${made.fragment}${tail}`);
    expect(result && "graph" in result).toBe(true);
  }
  // Anything else after the graph is still damage.
  for (const tail of ["&", "&=1", "x", "&play=1 2", "&play=<"]) {
    const result = await readShareFragment(`#${made.fragment}${tail}`);
    expect(result && "error" in result).toBe(true);
  }
});

beforeEach(() => {
  setPresenting(false);
  useGraph.setState({ settings: DEFAULT_SETTINGS, rows: [expression("y=a x+b", "ink"), expression("a=2", "ink"), { ...expression("b=1", "ink"), noSlider: true }, expression("c=3", "ink"), expression("x^2", "ink")], past: [], future: [] });
});

test("play starts the sliders only, and is not an undo step", () => {
  expect(playAllSliders()).toBe(2); // a and c; b has its slider off and the others are not parameters
  const rows = useGraph.getState().rows;
  expect(rows.map((r) => r.kind === "expression" && !!r.playing)).toEqual([false, true, false, true, false]);
  expect(useGraph.getState().past).toHaveLength(0);
  expect(playAllSliders()).toBe(0); // already playing
});

test("a launch asks for presentation and playback separately", () => {
  applyLaunch({ play: false, present: false });
  expect(isPresenting()).toBe(false);
  expect(useGraph.getState().rows.some((r) => r.kind === "expression" && r.playing)).toBe(false);
  applyLaunch({ play: true, present: true });
  expect(isPresenting()).toBe(true);
  expect(useGraph.getState().rows.some((r) => r.kind === "expression" && r.playing)).toBe(true);
});
