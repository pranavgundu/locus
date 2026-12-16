// The calculator's address.
const base = import.meta.env.BASE_URL.replace(/guide\/?$/, '');
export const app = import.meta.env.DEV ? 'http://localhost:1420/' : base;
/** Pictures and icons; `astro dev` serves these from the calculator's public folder too. */
export const appFiles = base;
