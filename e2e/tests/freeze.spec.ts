import { test, expect } from "@playwright/test";

// After an Arena crash (#48). The fixture's output is frozen until the button is pressed.
test("the page says that the picture is frozen and a person can end it", async ({ page }) => {
  const seen: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error" || m.type() === "warning") seen.push(`${m.type()}: ${m.text()}`);
  });
  page.on("pageerror", (e) => seen.push(`pageerror: ${e.message}`));

  await page.goto("/");
  const frozen = page.locator("#frozen");
  // The status is pushed every second.
  await expect(frozen).toContainText(/Obraz je zmrazený od \d\d:\d\d:\d\d/, { timeout: 10_000 });
  const since = await page.evaluate(async () => {
    const status = await (await fetch("/api/status")).json();
    return new Date(status.outputs[0].frozen_since_ms).toTimeString().slice(0, 8);
  });
  await expect(frozen).toContainText(since);

  const asked = page.waitForResponse((r) => r.url().endsWith("/api/outputs/live"));
  await page.getByRole("button", { name: "Ukázať živý obraz hneď" }).click();
  expect((await asked).status()).toBe(204);
  await expect(frozen).toHaveCount(0);
  expect(seen).toEqual([]);
});
