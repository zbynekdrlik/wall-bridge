import { defineConfig } from "@playwright/test";

// The page of `wall-server`, with films and scenes of its own. `npx playwright test -c wall.config.ts`
const port = 18940;

export default defineConfig({
  testDir: "wall",
  timeout: 60_000,
  // They share one wall.
  workers: 1,
  use: { baseURL: `http://127.0.0.1:${port}`, timezoneId: "Europe/Bratislava" },
  webServer: {
    command: `../target/debug/examples/wall_fixture ${port}`,
    env: { TZ: "Europe/Bratislava" },
    url: `http://127.0.0.1:${port}/api/status`,
  },
});
