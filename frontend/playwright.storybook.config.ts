import { defineConfig, devices } from "@playwright/test";

// Opens the static Storybook build (`pnpm build-storybook`) in a headless
// browser. Run with `pnpm test:storybook` after building it.
const PORT = 6106;

export default defineConfig({
  testDir: "./storybook-docs",
  fullyParallel: false,
  workers: 1,
  forbidOnly: !!process.env.CI,
  reporter: [["list"]],
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
  },
  webServer: {
    command: `pnpm exec vite preview --config storybook-docs/vite.preview.config.ts --outDir storybook-static --host 127.0.0.1 --port ${PORT} --strictPort`,
    url: `http://127.0.0.1:${PORT}/iframe.html`,
    reuseExistingServer: false,
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"] } }],
});
