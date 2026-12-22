import { test, expect, Page } from "@playwright/test";

// The preset editor (#40) on the fixture's made-up displays and Spout senders.

function watch(page: Page): string[] {
  const seen: string[] = [];
  page.on("console", (m) => {
    if (m.type() === "error" || m.type() === "warning") seen.push(`${m.type()}: ${m.text()}`);
  });
  page.on("pageerror", (e) => seen.push(`pageerror: ${e.message}`));
  return seen;
}

const card = (page: Page, name: string) =>
  page.locator("#senders .sender").filter({ has: page.getByText(name, { exact: true }) });
const output = (page: Page, i: number) => page.locator("#outputs .output").nth(i);

test("a 4K Spout is cut in four, sent to four outputs, saved and activated", async ({ page, request }) => {
  const seen = watch(page);
  const name = `Akcia ${Date.now()}`;
  await page.goto("/");
  await expect(page.locator("#preset-list .preset").first()).toContainText("SNV ● beží");
  await expect(page.locator("#outputs .output")).toHaveCount(1);
  await expect(page.locator("#join")).toBeChecked();

  await page.getByRole("button", { name: "+ Nový" }).click();
  await expect(page.locator("#outputs .output")).toHaveCount(4);
  await page.locator("#preset-name").fill(name);
  await page.locator("#preset-name").blur();
  await card(page, "Arena - 4K").getByRole("button", { name: "Použiť", exact: true }).click();
  await card(page, "Arena - 4K").getByRole("button", { name: "2 × 2" }).click();
  await expect(card(page, "Arena - 4K").locator("rect")).toHaveCount(4);
  for (let i = 0; i < 4; i++) {
    await output(page, i).getByLabel("Obraz").selectOption({ label: `Arena - 4K – výrez ${i + 1}` });
  }
  await output(page, 1).getByLabel("Frekvencia").selectOption({ label: "50 Hz" });
  await output(page, 2).getByLabel("Rozlíšenie").selectOption({ label: "3840 × 2160" });
  await expect(output(page, 2)).toContainText("Obraz má 1920 × 1080, výstup 3840 × 2160.");
  await page.getByLabel("Výrez 4: Šírka").fill("9999");
  await page.getByLabel("Výrez 4: Šírka").blur();
  await expect(page.getByLabel("Výrez 4: Šírka")).toHaveValue("1920");

  await page.locator("#preset-save").click();
  await expect(page.locator("#preset-msg")).toHaveText("Uložené. Výstupy sa nezmenili.");
  let file = await (await request.get("/api/presets")).json();
  expect(file.active).toBe("SNV");
  const saved = file.presets.find((p: { name: string }) => p.name === name);
  expect(saved.outputs.map((o: any) => [o.source.crop.x, o.source.crop.y])).toEqual([
    [0, 0], [1920, 0], [0, 1080], [1920, 1080],
  ]);
  expect(saved.outputs[1].mode).toEqual({ width: 1920, height: 1080, hz_milli: 50000 });
  expect(saved.outputs[2].mode).toEqual({ width: 3840, height: 2160, hz_milli: 60000 });

  // Switching asks first.
  await page.locator("#preset-activate").click();
  await page.locator("#preset-confirm").click();
  await expect(page.locator("#preset-msg")).toHaveText("Preset je zapnutý.");
  await page.reload();
  await expect(page.locator(".preset[aria-pressed=true]")).toContainText(`${name} ● beží`);
  await expect(output(page, 3).getByLabel("Obraz")).toHaveValue("3");
  await expect(output(page, 1).getByLabel("Frekvencia")).toHaveValue("50000");
  await expect(page.getByRole("button", { name: "Zmazať" })).toBeDisabled();

  // Back to SNV, and the test's preset goes.
  await page.locator(".preset", { hasText: "SNV" }).click();
  await page.locator("#preset-activate").click();
  await page.locator("#preset-confirm").click();
  await expect(page.locator(".preset", { hasText: "SNV" })).toContainText("● beží");
  await page.locator(".preset", { hasText: name }).click();
  await page.getByRole("button", { name: "Zmazať" }).click();
  await expect(page.locator(".preset", { hasText: name })).toHaveCount(0);
  file = await (await request.get("/api/presets")).json();
  expect(file.active).toBe("SNV");
  expect(file.presets).toHaveLength(1);
  expect(file.presets[0].outputs[0].mode.width).toBe(7680);
  expect(seen).toEqual([]);
});

test("a preset with a used name is refused in words and nothing is saved", async ({ page, request }) => {
  const seen = watch(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Duplikovať" }).click();
  await expect(page.locator("#preset-name")).toHaveValue("SNV (kópia)");
  await page.locator("#preset-name").fill("SNV");
  await page.locator("#preset-save").click();
  await expect(page.locator("#preset-msg")).toHaveText("Preset s názvom „SNV“ už existuje.");
  const file = await (await request.get("/api/presets")).json();
  expect(file.presets).toHaveLength(1);
  expect(seen).toEqual([]);
});
