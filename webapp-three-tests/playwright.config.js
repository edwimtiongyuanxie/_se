// Playwright E2E configuration (layer 3).
// Headless Chromium against the real Rust server binary. The server is
// started with a pinned "today" and the test-reset endpoint enabled so
// every test starts from an empty, deterministic state.
const { defineConfig } = require("@playwright/test");

const PORT = 3100;

module.exports = defineConfig({
  testDir: "./tests/e2e",
  // Tests share one server (and its in-memory store), so run them serially.
  workers: 1,
  fullyParallel: false,
  reporter: [["list"]],
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    headless: true,
    screenshot: "only-on-failure",
    trace: "retain-on-failure",
  },
  projects: [
    {
      name: "chromium",
      use: { browserName: "chromium" },
    },
  ],
  webServer: {
    command: "./server/target/debug/taskboard-server",
    url: `http://127.0.0.1:${PORT}/api/health`,
    reuseExistingServer: false,
    timeout: 30_000,
    env: {
      HOST: "127.0.0.1",
      PORT: String(PORT),
      ALLOW_TEST_RESET: "1",
      TODAY_OVERRIDE: "2026-12-18",
    },
  },
});
