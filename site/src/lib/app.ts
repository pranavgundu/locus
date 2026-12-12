// The calculator's address. It is served one level above the guide (dist/ beside dist/guide/),
// so its pictures, icons and `?example=` links are `../` from the guide's base. `astro dev`
// serves the guide alone, so links there go to the calculator's dev server instead.
const base = import.meta.env.BASE_URL.replace(/guide\/?$/, '');
export const app = import.meta.env.DEV ? 'http://localhost:1420/' : base;
/** Pictures and icons; `astro dev` serves these from the calculator's public folder too. */
export const appFiles = base;
