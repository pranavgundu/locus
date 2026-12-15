import { expect, test } from "bun:test";
import { parseEmbed } from "../../src/lib/embed";
import { embedSnippet, embedUrl } from "../../src/io/share";

test("the address says whether the page is an embed, with the list, and in which theme", () => {
  expect(parseEmbed("")).toBeNull();
  expect(parseEmbed("?example=a")).toBeNull();
  expect(parseEmbed("?embed=1")).toEqual({ list: false, theme: null });
  expect(parseEmbed("?embed")).toEqual({ list: false, theme: null });
  expect(parseEmbed("?embed=list")).toEqual({ list: true, theme: null });
  expect(parseEmbed("?embed=list&theme=dark")).toEqual({ list: true, theme: "dark" });
  expect(parseEmbed("?embed=1&theme=pink")).toEqual({ list: false, theme: null });
});

test("an embed address carries the graph fragment and the options", () => {
  Object.assign(globalThis, { location: { origin: "https://locus.gundu.dev", pathname: "/" } });
  expect(embedUrl("g=1.abc")).toBe("https://locus.gundu.dev/?embed=1#g=1.abc");
  expect(embedUrl("g=1.abc", { list: true, theme: "light" })).toBe("https://locus.gundu.dev/?embed=list&theme=light#g=1.abc");
});

test("the snippet escapes whatever a title or address could use to break out of an attribute", () => {
  const html = embedSnippet({ url: 'https://x.test/?embed=1&theme=dark#g=1.a"b', title: 'Say "hi" <script>&', width: 640, height: 420 });
  expect(html).toContain('src="https://x.test/?embed=1&amp;theme=dark#g=1.a&quot;b"');
  expect(html).toContain('title="Say &quot;hi&quot; &lt;script&gt;&amp;"');
  expect(html).not.toMatch(/<script|"hi"/);
  expect(html).toContain('width="640" height="420"');
  expect(embedSnippet({ url: "https://x.test/", title: "   ", width: 1, height: 2 })).toContain('title="Locus graph"');
});
