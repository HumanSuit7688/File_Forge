import { defineConfig } from "@playwright/test";

export default defineConfig({
  testDir: "./tests/web",
  use: { baseURL: "http://127.0.0.1:1420", channel: "msedge" },
  webServer: {
    command: "node node_modules/vite/bin/vite.js",
    url: "http://127.0.0.1:1420",
    reuseExistingServer: false,
  },
});
