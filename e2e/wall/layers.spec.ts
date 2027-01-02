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

test("an element shows a layer that no panel has", async ({ page }) => {
  const RIGHT: [number, number] = [0.9, 0.5];
  await page.goto("/");
  await press(page, "Scény");
  for (const name of ["Zdroj", "Vpredu"]) {
    await press(page, "+ Nová vrstva");
    await layers(page).getByLabel("Meno vrstvy").first().fill(name);
    await layers(page).getByLabel("Meno vrstvy").first().press("Tab");
  }
  const aside = layers(page).getByLabel("Na paneloch ju nevidno, ukazujú ju len iné vrstvy");
  await aside.last().check();
  await makeScene(page, "Plocha", "Zdroj");

  await makeScene(page, "Kópia", "Vpredu");
  await press(page, "+ Obraz vrstvy");
  const element = page.getByRole("region", { name: "Prvok", exact: true });
  const which = element.getByLabel("Ktorú vrstvu ukazuje");
  // The nearest one that lies behind, and all of them that do.
  await expect(which.locator("option:checked")).toHaveText("Zdroj");
  await expect(which.locator("option")).toHaveText(["Zdroj", "Základ"]);
  await element.getByRole("button", { name: "Výrez", exact: true }).click();
  const part = element.getByRole("group", { name: "Výrez z pódia" });
  const sides: [string, string][] = [["Zľava", "0"], ["Zhora", "0"], ["Šírka", "200"], ["Výška", "100"]];
  for (const [name, value] of sides) {
    await part.getByLabel(name).fill(value);
    await part.getByLabel(name).press("Tab");
  }
  const under = async () => (await page.locator(".top .board image").getAttribute("href"))!;
  await expectColour(page, under, GREEN, RIGHT);
  await save(page);

  await press(page, "Naživo");
  await expect(lane(page, "Zdroj")).toContainText("ukazujú ju len iné vrstvy");
  await card(page, "Modrá").click();
  await card(page, "Plocha").click();
  await expectColour(page, onTheWall, BLUE);
  await expectColour(page, onTheWall, BLUE, RIGHT);
  await card(page, "Kópia").click();
  await expectColour(page, onTheWall, GREEN, RIGHT);
  // As the layer goes, so does its picture.
  await lane(page, "Zdroj").getByRole("button", { name: "Zhasnúť" }).click();
  await expectColour(page, onTheWall, BLUE, RIGHT);
  await lane(page, "Vpredu").getByRole("button", { name: "Zhasnúť" }).click();
  // A layer with a scene stays.
  for (const name of ["Zdroj", "Vpredu"]) {
    await expect.poll(async () => (await layer(page, name)).on).toBeNull();
  }

  const { scenes, layers: now } = await state(page);
  const mine = scenes.filter((one: { scene: { name: string } }) => ["Plocha", "Kópia"].includes(one.scene.name));
  const gone = mine.map(({ key, scene }: { key: string; scene: object }) => [key, { was: scene }]);
  const was = now.filter((one: { key: string }) => one.key);
  const made = was.map(({ key, name, aside }: { key: string; name: string; aside?: boolean }) => ({ key, name, aside: !!aside }));
  const args = { scenes: Object.fromEntries(gone), layers: { was: made } };
  const done = await page.request.post("/api/v1/command", { data: { name: "change", args } });
  expect(done.ok(), await done.text()).toBe(true);
});

test("a layer begins by itself and goes on to its next scene", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová vrstva");
  await layers(page).getByLabel("Meno vrstvy").fill("Pozadie");
  await layers(page).getByLabel("Meno vrstvy").press("Tab");
  await layers(page).getByLabel("Jej prvá scéna príde sama, keď sa stena zapne").check();
  const every = layers(page).getByLabel("Ďalšia scéna príde sama po sekundách, 0 je nikdy");
  await expect(every).toHaveValue("0");
  // A scene takes a second to come, and then it is to be seen for a while.
  await every.fill("3");
  await every.press("Tab");
  await makeScene(page, "Zelená", "Pozadie");
  await makeScene(page, "Čierna", "Pozadie");
  await page.getByRole("region", { name: "Prvok", exact: true }).getByLabel("Farba", { exact: true }).fill("#000000");
  await save(page);

  await press(page, "Naživo");
  await expect(lane(page, "Pozadie")).toContainText("ďalšia scéna príde sama po 3 s");
  for (const on of [false, true]) {
    const done = await page.request.post("/api/v1/command", { data: { name: "turn", args: { on } } });
    expect(done.ok(), await done.text()).toBe(true);
  }
  await expectColour(page, onTheWall, GREEN);
  await expectColour(page, onTheWall, BLACK);
  await expectColour(page, onTheWall, GREEN);

  // And no more when somebody says so.
  await press(page, "Scény");
  await every.fill("0");
  await every.press("Tab");
  await save(page);
  await expect.poll(async () => (await state(page)).layers[1].every).toBeUndefined();
  await press(page, "Naživo");
  await lane(page, "Pozadie").getByRole("button", { name: "Zhasnúť" }).click();
  await expect.poll(async () => (await layer(page, "Pozadie")).on).toBeNull();

  const { scenes, layers: now } = await state(page);
  const mine = scenes.filter((one: { scene: { name: string } }) => ["Zelená", "Čierna"].includes(one.scene.name));
  const gone = mine.map(({ key, scene }: { key: string; scene: object }) => [key, { was: scene }]);
  const was = [{ key: now[1].key, name: "Pozadie", begins: true }];
  const args = { scenes: Object.fromEntries(gone), layers: { was } };
  const done = await page.request.post("/api/v1/command", { data: { name: "change", args } });
  expect(done.ok(), await done.text()).toBe(true);
});
