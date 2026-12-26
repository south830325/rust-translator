import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "tests/ui",
  testMatch: "*.test.mjs",
  timeout: 30000,
  use: { channel: "chrome", baseURL: "http://localhost:8765", viewport: { width: 1400, height: 900 } },
  webServer: { command: "node tests/serve.mjs", url: "http://localhost:8765", reuseExistingServer: false },
});
