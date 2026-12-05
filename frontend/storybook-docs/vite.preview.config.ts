import { defineConfig } from "vite";

// Serves the static Storybook build without the project's vite.config.ts,
// whose /api proxy would pass a story's requests to a running gitreant.
export default defineConfig({});
