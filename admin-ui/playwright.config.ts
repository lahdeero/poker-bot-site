import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const bffPort = 18080;
const uiPort = 15173;
const e2eDb = path.join(root, ".test-tmp", "e2e.sqlite");
const botBinary = path.join(root, "target", "debug", "calling-station");
const botRegistry = JSON.stringify([
  { id: "calling-station-a", name: "Calling Station A", player_id: 101, program: botBinary, args: [] },
  { id: "calling-station-b", name: "Calling Station B", player_id: 102, program: botBinary, args: [] },
]);

export default defineConfig({
  testDir: "./e2e",
  fullyParallel: false,
  workers: 1,
  forbidOnly: Boolean(process.env.CI),
  retries: process.env.CI ? 1 : 0,
  reporter: [["list"], ["html", { open: "never" }]],
  use: {
    baseURL: `http://127.0.0.1:${uiPort}`,
    trace: "on-first-retry",
    screenshot: "only-on-failure",
  },
  projects: [{ name: "chromium", use: { browserName: "chromium" } }],
  webServer: [
    {
      name: "admin-bff",
      command:
        `mkdir -p .test-tmp && rm -f ${JSON.stringify(e2eDb)} ${JSON.stringify(e2eDb + "-shm")} ${JSON.stringify(e2eDb + "-wal")} && exec ./target/debug/admin-bff`,
      cwd: root,
      env: {
        ADMIN_BIND: `127.0.0.1:${bffPort}`,
        ADMIN_DB: e2eDb,
        ADMIN_BOT_REGISTRY: botRegistry,
      },
      port: bffPort,
      reuseExistingServer: false,
      gracefulShutdown: { signal: "SIGTERM", timeout: 2_000 },
      timeout: 60_000,
    },
    {
      name: "admin-ui",
      command: `npm run dev -- --host 127.0.0.1 --port ${uiPort} --strictPort --bypass-lock`,
      cwd: path.join(root, "admin-ui"),
      env: { VITE_ADMIN_WS: `ws://127.0.0.1:${bffPort}/ws` },
      url: `http://127.0.0.1:${uiPort}`,
      reuseExistingServer: false,
      gracefulShutdown: { signal: "SIGTERM", timeout: 2_000 },
      timeout: 60_000,
    },
  ],
});
