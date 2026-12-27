import { defineConfig } from "@playwright/test";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const bffPort = 18080;
const uiPort = 15173;
const e2eDb = path.join(root, ".test-tmp", "e2e.sqlite");
const callingStationBinary = path.join(root, "target", "debug", "calling-station");
const aggressive70Binary = path.join(root, "target", "debug", "aggressive-70");
const botRegistry = JSON.stringify([
  { id: "calling-station-a", name: "Calling Station A", player_id: 101, program: callingStationBinary, args: [], description: "Checks or calls with every hand and never raises." },
  { id: "calling-station-b", name: "Calling Station B", player_id: 102, program: callingStationBinary, args: [], description: "Checks or calls with every hand and never raises." },
  { id: "aggressive-70-a", name: "Aggressive 70 A", player_id: 201, program: aggressive70Binary, args: [], description: "Loose-aggressive profile targeting about 70% preflop entry with value raises." },
  { id: "aggressive-70-b", name: "Aggressive 70 B", player_id: 202, program: aggressive70Binary, args: [], description: "Loose-aggressive profile targeting about 70% preflop entry with value raises." },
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
