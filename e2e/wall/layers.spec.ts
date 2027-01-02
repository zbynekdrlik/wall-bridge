import { expect, Page } from "@playwright/test";
import { BLUE, Colour, GREEN, card, expectColour, onTheWall, state, test } from "./tools";

const MIDDLE: [number, number] = [0.5, 0.5];
const BLACK: Colour = [0, 0, 0];

const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const layers = (page: Page) => page.getByRole("region", { name: "Vrstvy" });
const lane = (page: Page, name: string) => page.getByRole("region", { name: `Vrstva ${name}` });
const fader = (page: Page, name: string) => page.getByRole("slider", { name, exact: true });

type Playing = { name: string; on: { scene: string } | null; share: number; faded: Record<string, number> };
const layer = async (page: Page, name: string): Promise<Playing> =>
  (await state(page)).layers.find((one: Playing) => one.name === name);

async function save(page: Page) {
  await press(page, "Uložiť");
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
}

/** Takes the fader of a layer by its handle, which is at the one end, and brings it to the other. */
async function bring(page: Page, name: string, from: 0 | 1, to: 0 | 1) {
  const box = (await fader(page, name).boundingBox())!;
  const at = (end: number) => box.x + 9 + end * (box.width - 18);
  await page.mouse.move(at(from), box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(at(0.5), box.y + box.height / 2);
  await page.mouse.move(at(to), box.y + box.height / 2);
  await page.mouse.up();
}

/** Takes a fader with the mouse and goes so far with it, in points of the screen. It does not jump to the mouse. */
async function pull(page: Page, name: string, by: number) {
  const it = fader(page, name);
  await it.scrollIntoViewIfNeeded();
  const box = (await it.boundingBox())!;
  const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
  await page.mouse.move(x, y);
  await page.mouse.down();
  for (let step = 1; step <= 8; step++) await page.mouse.move(x, y + (by * step) / 8);
  await page.mouse.up();
}

/** A green field on the screen at the left, in a layer. */
async function makeScene(page: Page, name: string, of: string) {
  await press(page, "+ Nová scéna");
  const field = page.getByLabel("Meno scény", { exact: true });
  await field.fill(name);
  await field.press("Tab");
  await page.getByRole("region", { name: "Scéna", exact: true }).getByLabel("Vrstva").selectOption({ label: of });
  await press(page, "+ Farba");
  const element = page.getByRole("region", { name: "Prvok", exact: true });
  await element.getByLabel("Farba", { exact: true }).fill("#00ff00");
  await element.getByLabel("Zľava").fill("0");
  await element.getByLabel("Zľava").press("Tab");
}

test("every layer has a scene of its own on the wall, and a fader", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  // Nobody is asked for a layer as long as there is none.
  await expect(page.getByLabel("Vrstva", { exact: true })).toHaveCount(0);
  await press(page, "+ Nová vrstva");
  await layers(page).getByLabel("Meno vrstvy").fill("Mená");
  await layers(page).getByLabel("Meno vrstvy").press("Tab");
  await press(page, "+ Nová vrstva");
  await expect(layers(page).getByLabel("Meno vrstvy").first()).toHaveValue("Nová vrstva");
  await layers(page).getByRole("group", { name: "Vrstva Mená" }).getByRole("button", { name: "Dopredu" }).click();
  await expect(layers(page).getByLabel("Meno vrstvy").first()).toHaveValue("Mená");
  const other = layers(page).getByRole("group", { name: "Vrstva Nová vrstva" });
  await other.getByRole("button", { name: "Odstrániť" }).click();
  await other.getByRole("button", { name: "Naozaj odstrániť" }).click();
  await expect(other).toHaveCount(0);

  await makeScene(page, "OKSANA", "Mená");
  await expect(page.getByRole("heading", { name: "Mená", exact: true })).toBeVisible();
  // The next one is beside the one that somebody is at.
  await press(page, "+ Nová scéna");
  await expect(page.getByLabel("Vrstva", { exact: true }).locator("option:checked")).toHaveText("Mená");
  await press(page, "Späť");
  await save(page);

  await press(page, "Naživo");
  await expect(lane(page, "Mená").locator(".scene")).toHaveCount(1);
  await expect(lane(page, "Základ").getByRole("button", { name: "Modrá" })).toBeVisible();
  await card(page, "Modrá").click();
  await card(page, "OKSANA").click();
  await expectColour(page, onTheWall, GREEN);
  await expectColour(page, onTheWall, BLUE, MIDDLE);
  await expect(card(page, "Modrá")).toHaveClass(/live/);
  await expect(card(page, "OKSANA")).toHaveClass(/live/);
  await expect(page.locator(".caption b")).toHaveText("Modrá + OKSANA");

  // Its layer goes down, and comes back.
  const whole = "Stmievač vrstvy Mená";
  await bring(page, whole, 1, 0);
  await expect.poll(async () => (await layer(page, "Mená")).share).toBe(0);
  await expect(page.getByRole("textbox", { name: whole })).toHaveValue("0");
  await expectColour(page, onTheWall, BLUE);
  await bring(page, whole, 0, 1);
  await expect.poll(async () => (await layer(page, "Mená")).share).toBe(1);
  await expectColour(page, onTheWall, GREEN);
  // The same for one element, here with the keys.
  await fader(page, "OKSANA: farba").press("ArrowDown");
  await expect.poll(async () => (await layer(page, "Mená")).faded.farba).toBeCloseTo(0.97, 2);
  await pull(page, "OKSANA: farba", 400);
  await expect.poll(async () => (await layer(page, "Mená")).faded.farba).toBe(0);
  await expectColour(page, onTheWall, BLUE);
  // It is as usual again when the scene comes again.
  await card(page, "OKSANA").click();
  await expect(fader(page, "OKSANA: farba")).toHaveAttribute("aria-valuenow", "100");
  await expectColour(page, onTheWall, GREEN);

  await lane(page, "Základ").getByRole("button", { name: "Zhasnúť" }).click();
  await expectColour(page, onTheWall, BLACK, MIDDLE);
  await expectColour(page, onTheWall, GREEN);
  await expect(lane(page, "Základ").getByRole("button", { name: "Zhasnúť" })).toBeDisabled();
  await expect(card(page, "Modrá")).not.toHaveClass(/live/);
  expect((await state(page)).on).toBeNull();
});

test("an element waits for its fader, and a layer that is on the wall stays", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await card(page, "OKSANA").click();
  await page.getByRole("region", { name: "Prvky" }).getByRole("button", { name: /^farba/ }).click();
  await page.getByLabel(/^Čaká zhasnutý/).check();
  await save(page);
  await press(page, "Naživo");
  await card(page, "Modrá").click();
  await card(page, "OKSANA").click();
  await expect(fader(page, "OKSANA: farba")).toHaveAttribute("aria-valuenow", "0");
  await expectColour(page, onTheWall, BLUE);
  await pull(page, "OKSANA: farba", -400);
  await expect(fader(page, "OKSANA: farba")).toHaveAttribute("aria-valuenow", "100");
  await expectColour(page, onTheWall, GREEN);

  await press(page, "Scény");
  const row = layers(page).getByRole("group", { name: "Vrstva Mená" });
  await expect(row).toContainText("Je z nej scéna na stene.");
  await expect(row.getByRole("button", { name: "Odstrániť" })).toHaveCount(0);
  await press(page, "Naživo");
  await lane(page, "Mená").getByRole("button", { name: "Zhasnúť" }).click();
  await expectColour(page, onTheWall, BLUE);

  // The scene goes with what it was made for, and the page has one list again.
  await press(page, "Scény");
  await card(page, "OKSANA").click();
  await press(page, "Odstrániť scénu");
  await press(page, "Naozaj odstrániť");
  await row.getByRole("button", { name: "Odstrániť" }).click();
  await row.getByRole("button", { name: "Naozaj odstrániť" }).click();
  await save(page);
  await expect.poll(async () => (await state(page)).layers.length).toBe(1);
  await expect(page.getByRole("heading", { name: "Základ" })).toHaveCount(0);
  await press(page, "Naživo");
  await expect(card(page, "Modrá")).toHaveClass(/live/);
});
