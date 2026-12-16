// @ts-check
// The Locus guide, built with Starlight into the calculator's output as dist/guide/.
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { createReadStream, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import process from 'node:process';

// Where the guide is served. The calculator sits one level up, at the site root, so the
// guide reaches its pictures, icons and the app itself through `../`. CD sets this to the
// GitHub Pages path (e.g. /locus/guide); the desktop app and local builds use /guide.
const base = process.env.LOCUS_SITE_BASE || '/guide';
const appPublic = fileURLToPath(new URL('../public/', import.meta.url));

/** In `astro dev`, serve the calculator's public files (gallery pictures, icons) beside the guide,
 *  as the combined build does. */
const appFiles = {
	name: 'locus-app-public',
	/** @param {import('vite').ViteDevServer} server */
	configureServer(server) {
		server.middlewares.use((req, res, next) => {
			const path = decodeURIComponent((req.url ?? '').split('?')[0]);
			if (!/^\/(gallery\/[\w-]+\.webp|favicon\.(svg|ico)|apple-touch-icon\.png)$/.test(path)) return next();
			const file = appPublic + path.slice(1);
			if (!existsSync(file)) return next();
			res.setHeader('Content-Type', path.endsWith('.webp') ? 'image/webp' : path.endsWith('.svg') ? 'image/svg+xml' : path.endsWith('.png') ? 'image/png' : 'image/x-icon');
			createReadStream(file).pipe(res);
		});
	},
};

export default defineConfig({
	base,
	trailingSlash: 'always',
	outDir: '../dist/guide',
	vite: {
		plugins: [appFiles],
		// The guide reads the example list, the editor's typesetter and the fonts from the app.
		server: { fs: { allow: ['..'] } },
	},
	integrations: [
		starlight({
			title: 'Locus Guide',
			description: 'How to use the Locus graphing calculator: typing math, graphs, sliders, calculus, statistics, tables and regression, 3D, and more.',
			logo: { light: '../docs/brand/logo.svg', dark: '../docs/brand/logo-dark.svg', alt: 'Locus' },
			// Resolved against `base`, so this is the calculator's icon one level up.
			favicon: '../favicon.svg',
			head: [
				{ tag: 'link', attrs: { rel: 'apple-touch-icon', href: `${base.replace(/guide\/?$/, '')}apple-touch-icon.png` } },
				// Follow the theme chosen in the calculator before the page paints (see Theme.astro).
				{ tag: 'script', content: `try{const t=localStorage.getItem('locus:theme');if(t)localStorage.setItem('starlight-theme',t==='system'?'':t)}catch{}` },
			],
			customCss: ['./src/styles/locus.css'],
			components: {
				SocialIcons: './src/components/Link.astro',
				ThemeSelect: './src/components/Theme.astro',
			},
			pagination: true,
			lastUpdated: false,
			sidebar: [
				{ label: 'Getting started', link: '/' },
				{ label: 'Example gallery', slug: 'gallery' },
				{
					label: 'Using Locus',
					items: [
						'typing', 'graphing', 'sliders', 'curves', 'calculus', 'statistics', 'introstats', 'tables',
						'matrices', 'geometry', '3d', 'complex', 'organize', 'navigate',
					],
				},
				{ label: 'Reference', items: ['reference', 'settings', 'saving', 'keys', 'trouble'] },
			],
		}),
	],
});
