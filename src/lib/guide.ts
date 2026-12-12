/** The user guide (site/, built with Starlight into dist/guide/ beside the calculator). The dev
 *  server serves only the calculator, so in development the guide is `bun run site:dev`. */
export const GUIDE = import.meta.env.DEV ? "http://localhost:4321/guide/" : "guide/";
