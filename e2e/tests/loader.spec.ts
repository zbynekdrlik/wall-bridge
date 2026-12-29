import { test, expect } from "@playwright/test";

// The page's program does not come (#66): the page says so instead of staying empty.
for (const [what, address] of [
  ["WebAssembly", "**/*_bg.wasm"],
  ["script", "**/wb-ui-*.js"],
  ["loader", "**/wstack-load.js"],
]) {
  test(`without its ${what} the page says that it did not load`, async ({ page }) => {
    await page.route(address, (route) => route.abort());
    await page.goto("/");
    await expect(page.getByText("Stránka sa nenačítala.")).toBeVisible();
    await expect(page.locator("#loading")).toBeHidden();
    await expect(page.locator("#version")).toHaveCount(0);

    // The button is the way back once the program comes.
    await page.unroute(address);
    const seen: string[] = [];
    page.on("console", (m) => {
      if (m.type() === "error" || m.type() === "warning") seen.push(`${m.type()}: ${m.text()}`);
    });
    page.on("pageerror", (e) => seen.push(`pageerror: ${e.message}`));
    await page.getByRole("button", { name: "Skúsiť znova" }).click();
    await expect(page.locator("#state")).toBeVisible();
    await expect(page.locator("#loading")).toHaveCount(0);
    await expect(page.locator("#failed")).toHaveCount(0);
    expect(seen).toEqual([]);
  });
}
