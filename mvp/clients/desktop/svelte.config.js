import adapter from '@sveltejs/adapter-static';
import { vitePreprocess } from '@sveltejs/vite-plugin-svelte';

/** @type {import('@sveltejs/kit').Config} */
const config = {
	preprocess: vitePreprocess(),
	kit: {
		// Tauri serves the built output as static files: single-page app,
		// everything falls back to index.html.
		adapter: adapter({ fallback: 'index.html' })
	}
};

export default config;
