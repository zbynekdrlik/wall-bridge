import { defineConfig } from "@playwright/test";

// The page of the program, with films and scenes of its own.
const port = 18940;

export default defineConfig({
  testDir: "wall",
  timeout: 60_000,
  // They share one wall.
  workers: 1,
  // And one of the first tests needs one that was never used.
  projects: [
    { name: "wall", testMatch: "wall.spec.ts" },
    { name: "scenes", testMatch: "scenes.spec.ts" },
    { name: "stage", testMatch: "stage.spec.ts" },
    { name: "layers", testMatch: "layers.spec.ts" },
    { name: "effects", testMatch: "effects.spec.ts" },
    { name: "shows", testMatch: "shows.spec.ts" },
  ],
  use: { baseURL: `http://127.0.0.1:${port}`, timezoneId: "Europe/Bratislava" },
  webServer: {
    command: `exec ../target/debug/examples/wall_fixture ${port} >fixture.log 2>&1`,
    env: { TZ: "Europe/Bratislava" },
    url: `http://127.0.0.1:${port}/api/status`,
  },
});
