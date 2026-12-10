import { sveltekit } from '@sveltejs/kit/vite';
import { defineConfig } from 'vite';

export default defineConfig({
	plugins: [sveltekit()],
	// Tauri dev server: fixed port so src-tauri/tauri.conf.json devUrl matches.
	server: {
		port: 1420,
		strictPort: true
	},
	// Tauri needs a single static entry point; keep the default build output.
	build: {
		target: 'es2022'
	}
});
