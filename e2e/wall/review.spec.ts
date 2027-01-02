import { expect, Page } from "@playwright/test";
import { RED, expectColour, onTheWall, standAsInTheHall, state, test } from "./tools";

// What a review of the arrangements and the photo of the stage (#74) found.

const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const part = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

type Saved = { key: string; scene: { fade: number; element: object[] } };
const oznamy = async (page: Page) =>
  (await state(page)).scenes.find((one: Saved) => one.key === "oznamy").scene;

async function command(page: Page, name: string, args: object) {
  expect((await page.request.post("/api/v1/command", { data: { name, args } })).ok()).toBe(true);
}

/** The red film of "Oznamy" is on the left panel, and nothing else. */
async function onTheLeft(page: Page) {
  const was = await oznamy(page);
  const red = { ...was.element[0], on: ["vľavo"] } as Record<string, unknown>;
  delete red.place;
  const to = { ...was, element: [red, ...was.element.slice(1)] };
  await command(page, "change", { scenes: { oznamy: { to, was } } });
  return was;
}

async function back(page: Page, hall: unknown, scene: unknown) {
  await standAsInTheHall(page, hall);
  await command(page, "change", { scenes: { oznamy: { to: scene, was: await oznamy(page) } } });
}

async function rename(page: Page, to: string) {
  await press(page, "Pódium");
  await part(page, "Čo je na pódiu").getByRole("button", { name: /^vľavo/ }).click();
  await part(page, "Panel").getByLabel("Meno", { exact: true }).fill(to);
  await part(page, "Panel").getByLabel("Meno", { exact: true }).press("Tab");
}

test("a scene that is changed and not saved yet can be saved after a panel got another name", async ({ page }) => {
  await page.goto("/");
  const { stage: hall } = await state(page);
  const scene = await onTheLeft(page);
  await press(page, "Scény");
  await page.locator(".scene", { hasText: "Oznamy" }).click();
  const fade = page.getByLabel("Prechod (sekundy)", { exact: true });
  await fade.fill("3");
  await fade.press("Tab");
  await rename(page, "krídlo");
  await press(page, "Uložiť");
  await expect.poll(async () => (await oznamy(page)).element[0].on).toEqual(["krídlo"]);
  // Nobody else is there.
  await press(page, "Scény");
  await press(page, "Uložiť");
  const saved = async () => (await oznamy(page)).fade;
  await expect.poll(saved, { timeout: 3_000 }).toBe(3).catch(() => {});
  const is_told = await page.getByText("medzitým zmenil niekto iný").count();
  if (is_told) await press(page, "Nechať moje");
  await expect.poll(saved, { timeout: 3_000 }).toBe(3).catch(() => {});
  const wrong = await part(page, "Takto sa to nedá uložiť").allInnerTexts();
  const fades = await saved();
  await back(page, hall, scene);
  expect({ is_told, fades, wrong }).toEqual({ is_told: 0, fades: 3, wrong: [] });
});

test("who keeps their stage does not take a panel away from the scenes", async ({ page }) => {
  await page.goto("/");
  const { stage: hall } = await state(page);
  const scene = await onTheLeft(page);
  await command(page, "start", { scene: "oznamy" });
  await expectColour(page, onTheWall, RED);
  // One moves a panel and has not saved that yet.
  await press(page, "Pódium");
  await part(page, "Čo je na pódiu").getByRole("button", { name: /^stred/ }).click();
  await part(page, "Panel").getByLabel("Jas").fill("90");
  // Somebody else gives the left panel another name.
  const was = (await state(page)).stage;
  const to = structuredClone(was);
  to.panel[0].name = "krídlo";
  await command(page, "stage", { to, was, renamed: { krídlo: "vľavo" } });
  await expectColour(page, onTheWall, RED);
  await press(page, "Uložiť");
  await press(page, "Nechať moje");
  await expect.poll(async () => (await state(page)).stage.panel[0].name).toBe("vľavo");
  await page.waitForTimeout(1500);
  const { troubles } = await state(page);
  const on = (await oznamy(page)).element[0].on;
  const red = await expectColour(page, onTheWall, RED).then(() => true, () => false);
  await back(page, hall, scene);
  expect({ on, red, troubles }).toEqual({ on: ["vľavo"], red: true, troubles: [] });
});
