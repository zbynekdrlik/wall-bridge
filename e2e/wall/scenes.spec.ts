import { expect, Page } from "@playwright/test";
import { BLUE, Colour, GREEN, RED, card, drag, expectColour, onTheWall, state, test } from "./tools";

// The scenes of the other tests stay as they are: every test here makes its own and takes it away again.

const WHOLE = [2580, 360];
const YELLOW: Colour = [255, 204, 0];

const board = (page: Page) => page.getByRole("group", { name: "Scéna", exact: true });
const element = (page: Page) => page.getByRole("region", { name: "Prvok", exact: true });
const look = (page: Page) => page.getByRole("region", { name: "Vzhľad prvku" });
const elements = (page: Page) => page.getByRole("region", { name: "Prvky" });
const scene = (page: Page) => page.getByRole("region", { name: "Scéna", exact: true });
const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();

/** The scene that is made here, as the program draws it. */
const drawn = (page: Page) => async () => (await page.locator(".board image").getAttribute("href"))!;

type Saved = { key: string; scene: { name: string; fade: number; element: { name: string }[] } };

/** What the program has under this name. */
const saved = async (page: Page, name: string): Promise<Saved | undefined> =>
  (await state(page)).scenes.find((one: Saved) => one.scene.name === name);

async function save(page: Page) {
  await press(page, "Uložiť");
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
}

async function write(page: Page, name: string, value: string) {
  const field = page.getByLabel(name, { exact: true });
  await field.fill(value);
  await field.press("Tab");
}

async function newScene(page: Page, name: string) {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Meno scény", name);
}

/** Somebody else makes this of a scene. */
async function elsewhere(page: Page, name: string, to: object | undefined) {
  const { key, scene } = (await saved(page, name))!;
  const swap = { to: to && { ...scene, ...to }, was: scene };
  const data = { name: "change", args: { scenes: { [key]: swap } } };
  expect((await page.request.post("/api/v1/command", { data })).ok()).toBe(true);
}

/** What is on the wall stays there, so another one comes first. */
async function takeAway(page: Page, name: string) {
  const { key } = (await saved(page, name))!;
  if ((await state(page)).on?.scene === key) {
    const data = { name: "start", args: { scene: "modra" } };
    expect((await page.request.post("/api/v1/command", { data })).ok()).toBe(true);
    await expect.poll(async () => (await state(page)).on.scene).toBe("modra");
  }
  await elsewhere(page, name, undefined);
}

test("a scene is put together with the mouse, and is on the wall when somebody wants it there", async ({ page }) => {
  await newScene(page, "Vianoce");
  await expect(page.getByText("Scéna je prázdna")).toBeVisible();
  await press(page, "+ Film");
  await element(page).getByRole("button", { name: "green", exact: true }).click();
  await expectColour(page, drawn(page), GREEN);
  await press(page, "+ Farba");
  await element(page).getByLabel("Farba", { exact: true }).fill("#ffcc00");
  await expectColour(page, drawn(page), YELLOW, [0.5, 0.5]);
  await expectColour(page, drawn(page), GREEN);

  // From the screen in the middle to the one on the left, where it holds on to the edge.
  await drag(page, board(page), WHOLE, [1290, 180], [433, 178]);
  await expect(element(page).getByLabel("Zľava")).toHaveValue("0");
  await expect(element(page).getByLabel("Zhora")).toHaveValue("0");
  await expectColour(page, drawn(page), YELLOW);
  await expectColour(page, drawn(page), GREEN, [0.5, 0.5]);
  // Its corner, and with Shift it keeps its shape.
  await page.keyboard.down("Shift");
  await drag(page, board(page), WHOLE, [859, 359], [430, 180]);
  await page.keyboard.up("Shift");
  await expect.poll(async () => Number(await element(page).getByLabel("Šírka").inputValue())).toBeLessThan(440);
  const sides = ["Šírka", "Výška"].map((side) => element(page).getByLabel(side).inputValue());
  const [width, height] = (await Promise.all(sides)).map((side) => Number(side.replace(",", ".")));
  expect(width / height).toBeCloseTo(860 / 360, 1);
  await press(page, "Späť");
  await expect(element(page).getByLabel("Šírka")).toHaveValue("860");

  await press(page, "+ Text");
  await page.getByLabel("Text", { exact: true }).fill("POKOJ");
  await press(page, "Cez celé");
  await expect(element(page).getByLabel("Šírka")).toHaveValue("2580");
  // What is in front is first in the list.
  const names = elements(page).locator(".ws-row > span");
  await expect(names).toHaveText(["text", "farba", "film"]);
  await elements(page).getByRole("button", { name: /^farba/ }).click();
  await press(page, "Dozadu");
  await expect(names).toHaveText(["text", "film", "farba"]);
  await expectColour(page, drawn(page), GREEN);
  await press(page, "Dopredu");
  await expectColour(page, drawn(page), YELLOW);

  // The program knows nothing of it until it is saved, and the wall until somebody says so.
  await expect(card(page, "Vianoce")).toContainText("nová");
  expect(await saved(page, "Vianoce")).toBeUndefined();
  await expect(page.getByRole("button", { name: "Dať na stenu" })).toBeDisabled();
  await save(page);
  const is = (await saved(page, "Vianoce"))!.scene;
  expect(is.element.map((one) => one.name)).toEqual(["film", "farba", "text"]);
  expect(is.element[1]).toMatchObject({ colour: "#ffcc00", place: [0, 0, 860, 360] });
  expect(is.element[2]).toMatchObject({ text: "POKOJ", style: "nadpis" });
  await press(page, "Dať na stenu");
  await expect(card(page, "Vianoce")).toContainText("na stene");
  await expectColour(page, onTheWall, YELLOW);
  await expectColour(page, onTheWall, GREEN, [0.9, 0.05]);

  // A change of it waits for a person too.
  await elements(page).getByRole("button", { name: /^farba/ }).click();
  await press(page, "Odstrániť");
  await save(page);
  await expectColour(page, onTheWall, YELLOW);
  await press(page, "Ukázať zmeny na stene");
  await expectColour(page, onTheWall, GREEN);
  await takeAway(page, "Vianoce");
});

test("somebody who wants it changes the wall itself", async ({ page }) => {
  await newScene(page, "Naostro");
  await press(page, "+ Farba");
  await press(page, "Cez celé");
  await expect(page.getByRole("button", { name: "Meniť naživo" })).toBeDisabled();
  await save(page);
  await press(page, "Dať na stenu");
  const live = page.getByRole("button", { name: "Meniť naživo" });
  await live.click();
  await expect(live).toHaveAttribute("aria-pressed", "true");
  for (const [hex, wanted] of [["#ff0000", RED], ["#0000ff", BLUE]] as const) {
    await element(page).getByLabel("Farba", { exact: true }).fill(hex);
    await expectColour(page, onTheWall, wanted);
  }
  await press(page, "Späť");
  await expectColour(page, onTheWall, RED);
  // One change right after another, before the wall has shown the first.
  for (const hex of ["#ffcc00", "#0000ff", "#00ff00"]) {
    await element(page).getByLabel("Farba", { exact: true }).fill(hex);
  }
  await expectColour(page, onTheWall, GREEN);
  // What is made in other scenes waits, also when it cannot be.
  const fade = (await saved(page, "Oznamy"))!.scene.fade;
  await card(page, "Oznamy").click();
  await expect(live).toHaveAttribute("aria-pressed", "false");
  await write(page, "Prechod (sekundy)", "99");
  await card(page, "Naostro").click();
  await live.click();
  await elements(page).getByRole("button", { name: /^farba/ }).click();
  await element(page).getByLabel("Farba", { exact: true }).fill("#ff0000");
  await expectColour(page, onTheWall, RED);
  expect((await saved(page, "Oznamy"))!.scene.fade).toBe(fade);
  await press(page, "Zahodiť zmeny");
  // What is on the wall cannot be taken away.
  await expect(scene(page)).toContainText("Scéna je na stene");
  await expect(page.getByRole("button", { name: "Odstrániť scénu" })).toHaveCount(0);
  // It is over when they go elsewhere.
  await press(page, "Príprava");
  await press(page, "Scény");
  await expect(live).toHaveAttribute("aria-pressed", "false");
  await takeAway(page, "Naostro");
});

test("scenes are copied, change their order and go away, and every step can be taken back", async ({ page }) => {
  await newScene(page, "Jar");
  await press(page, "+ Farba");
  await press(page, "Kópia scény");
  await write(page, "Meno scény", "Leto");
  const names = page.locator(".scene > span > span");
  await expect(names).toHaveText(["Modrá", "Kázeň", "Oznamy", "Jar", "Leto"]);
  await press(page, "Skôr");
  await expect(names).toHaveText(["Modrá", "Kázeň", "Oznamy", "Leto", "Jar"]);
  await save(page);
  await page.reload();
  await press(page, "Scény");
  await expect(names).toHaveText(["Modrá", "Kázeň", "Oznamy", "Leto", "Jar"]);

  await card(page, "Jar").click();
  await press(page, "Odstrániť scénu");
  await press(page, "Naozaj odstrániť");
  await expect(names).toHaveText(["Modrá", "Kázeň", "Oznamy", "Leto"]);
  await press(page, "Späť");
  await expect(names).toHaveText(["Modrá", "Kázeň", "Oznamy", "Leto", "Jar"]);
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  await card(page, "Jar").click();
  await press(page, "Odstrániť scénu");
  await press(page, "Naozaj odstrániť");
  await card(page, "Leto").click();
  await press(page, "Odstrániť scénu");
  await press(page, "Naozaj odstrániť");
  await save(page);
  expect((await state(page)).scenes).toHaveLength(3);
});

test("what people chose for a day stays with an element that gets another name", async ({ page }) => {
  await newScene(page, "Leto");
  await page.getByRole("button", { name: "Príprava" }).click();
  await page.getByLabel("Deň").fill("2037-01-04");
  await press(page, "Scény");
  await press(page, "+ Film");
  await element(page).getByRole("button", { name: "green", exact: true }).click();
  await look(page).getByLabel("Pripravuje sa na každý deň").check();
  await save(page);
  // From now on a film is chosen for the day, and that is saved by itself.
  await expect(element(page)).toContainText("Toto je na deň nedeľa 4. 1.");
  await element(page).getByRole("button", { name: "red", exact: true }).click();
  await expectColour(page, drawn(page), RED);
  const { key } = (await saved(page, "Leto"))!;
  const chosen = async () => (await state(page)).days["2037-01-04"][key];
  await expect.poll(chosen).toEqual({ film: "red.mov" });
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  await write(page, "Meno prvku", "pozadie");
  await expectColour(page, drawn(page), RED);
  await save(page);
  await expect.poll(chosen).toEqual({ pozadie: "red.mov" });
  // Also over a step back.
  await press(page, "Späť");
  await expect(element(page).getByLabel("Meno prvku")).toHaveValue("film");
  await save(page);
  await expect.poll(chosen).toEqual({ film: "red.mov" });
  await expectColour(page, drawn(page), RED);
  await takeAway(page, "Leto");
});

test("an element lies on the panels that somebody says, and may be larger than the wall", async ({ page }) => {
  await newScene(page, "Panely");
  await press(page, "+ Farba");
  await element(page).getByLabel("Farba", { exact: true }).fill("#ff0000");
  const on = element(page).getByRole("group", { name: "Na čom ho vidno" });
  await press(page, "Cez všetko");
  await expectColour(page, drawn(page), RED);
  await on.getByRole("button", { name: "vľavo" }).click();
  await expectColour(page, drawn(page), [0, 0, 0]);
  await expectColour(page, drawn(page), RED, [0.5, 0.5]);
  // So it does not go with the mouse.
  await drag(page, board(page), WHOLE, [1290, 180], [700, 180]);
  await expect(element(page).getByText("Jeden obraz cez všetko, čo je vybrané.")).toBeVisible();
  await press(page, "Voľne");
  await expect(element(page).getByLabel("Zľava")).toHaveValue("860");
  await on.getByRole("button", { name: "všade" }).click();

  await write(page, "Výška", "1000");
  await press(page, "Vidieť aj mimo steny");
  const view = async () => (await board(page).getAttribute("viewBox"))!.split(" ").map(Number);
  const [, top, , height] = await view();
  expect(top).toBeLessThan(0);
  expect(top + height).toBeGreaterThan(1000);
  await write(page, "Otočený (stupne)", "90");
  await press(page, "Vidieť aj mimo steny");
  expect(await view()).toEqual([0, 0, ...WHOLE]);
  await press(page, "Zahodiť zmeny");
  await expect(card(page, "Panely")).toHaveCount(0);
});

test("a style of letters is made and changed, and is where it is used", async ({ page }) => {
  await newScene(page, "Písmo");
  await press(page, "+ Text");
  const styles = page.getByRole("region", { name: "Štýly písma" });
  await styles.getByLabel("Nový štýl").fill("veľké");
  await styles.getByLabel("Nový štýl").press("Enter");
  const one = styles.getByRole("group", { name: "Štýl veľké" });
  await one.getByLabel("Najväčšia veľkosť").fill("300");
  await one.getByLabel("Medzi písmenami (%)").fill("-6");
  await one.getByLabel("Medzi písmenami (%)").press("Tab");
  await one.getByLabel("Obrys").check();
  await one.getByLabel("Tieň", { exact: true }).check();
  await one.getByLabel("Veľké písmená").check();
  await one.getByRole("group", { name: "Zarovnanie do strán" }).getByRole("button", { name: "Vľavo" }).click();
  // Nobody uses it yet, so it can go away.
  await expect(one.getByRole("button", { name: "Odstrániť štýl" })).toBeVisible();
  await element(page).getByLabel("Štýl písma").selectOption("veľké");
  await expect(one).toContainText("Používa ho: Písmo");
  await expect(one.getByRole("button", { name: "Odstrániť štýl" })).toHaveCount(0);
  await save(page);
  const { style } = (await state(page)).look;
  expect(style["veľké"]).toMatchObject({ size: 300, spacing: -0.06, capitals: true, across: "left", outline: { width: 6 } });
  expect(style.nadpis.size).not.toBe(300);

  await elements(page).getByRole("button", { name: /^text/ }).click();
  await element(page).getByLabel("Štýl písma").selectOption("nadpis");
  await styles.getByRole("button", { name: "veľké", exact: true }).click();
  await one.getByRole("button", { name: "Odstrániť štýl" }).click();
  await one.getByRole("button", { name: "Naozaj odstrániť" }).click();
  await save(page);
  expect(Object.keys((await state(page)).look.style)).toEqual(["nadpis"]);
  await takeAway(page, "Písmo");
});

test("what cannot be is said in words, and nobody overwrites anybody else unseen", async ({ page }) => {
  await newScene(page, "Spolu");
  await press(page, "+ Farba");
  await write(page, "Prechod (sekundy)", "99");
  const wrong = page.getByRole("region", { name: "Takto sa to nedá uložiť" });
  await expect(wrong).toContainText("Spolu: prechod scény musí mať 0 až 10 sekúnd");
  await expect(page.getByRole("button", { name: "Uložiť" })).toBeDisabled();
  await write(page, "Prechod (sekundy)", "2");
  await expect(wrong).toHaveCount(0);
  await save(page);

  // Another scene that somebody else changes is seen here, and what is made here stays.
  await write(page, "Prechod (sekundy)", "3");
  await elsewhere(page, "Oznamy", { name: "Oznamy!" });
  await expect(card(page, "Oznamy!")).toBeVisible();
  await expect(scene(page).getByLabel("Prechod (sekundy)")).toHaveValue("3");
  await elsewhere(page, "Oznamy!", { name: "Oznamy" });
  // The same scene is a question for who is here.
  await elsewhere(page, "Spolu", { fade: 5 });
  await press(page, "Uložiť");
  await expect(page.getByText("Scénu alebo štýl medzitým zmenil niekto iný")).toBeVisible();
  await expect(scene(page).getByLabel("Prechod (sekundy)")).toHaveValue("5");
  // What somebody makes of another scene before they answer stays too.
  await elsewhere(page, "Oznamy", { name: "Oznamy!" });
  await expect(card(page, "Oznamy!")).toBeVisible();
  await press(page, "Nechať moje");
  await expect.poll(async () => (await saved(page, "Spolu"))!.scene.fade).toBe(3);
  expect(await saved(page, "Oznamy!")).toBeDefined();
  await elsewhere(page, "Oznamy!", { name: "Oznamy" });
  await takeAway(page, "Spolu");
});

test("who has chosen an element changes that one, whatever goes before it", async ({ page }) => {
  await newScene(page, "Poradie");
  await press(page, "+ Film");
  await press(page, "+ Text");
  await press(page, "Dozadu");
  await press(page, "Späť");
  await expect(element(page).getByLabel("Meno prvku")).toHaveValue("text");
  await save(page);
  const { scene: is } = (await saved(page, "Poradie"))!;
  await elsewhere(page, "Poradie", { element: [{ ...is.element[0], name: "nový" }, ...is.element] });
  await expect(elements(page).locator(".ws-row > span")).toHaveText(["text", "film", "nový"]);
  await expect(element(page).getByLabel("Meno prvku")).toHaveValue("text");
  await press(page, "Odstrániť");
  await save(page);
  expect((await saved(page, "Poradie"))!.scene.element.map((one) => one.name)).toEqual(["nový", "film"]);
  // When its scene goes away, nothing of the next one is chosen.
  await elements(page).getByRole("button", { name: /^film/ }).click();
  await takeAway(page, "Poradie");
  await expect(card(page, "Poradie")).toHaveCount(0);
  await expect(element(page)).toHaveCount(0);
});

test("two people can make a new scene at the same time", async ({ page, context }) => {
  const other = await context.newPage();
  await newScene(page, "Ráno");
  await newScene(other, "Večer");
  await save(other);
  await save(page);
  for (const name of ["Ráno", "Večer"]) {
    await expect(card(page, name)).toBeVisible();
    expect(await saved(page, name)).toBeDefined();
  }
  await other.close();
  for (const name of ["Ráno", "Večer"]) await takeAway(page, name);
});

test("a scene can be made on a phone", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  await newScene(page, "Mobil");
  for (const one of ["+ Film", "+ Farba", "+ Text", "+ Živý obraz", "+ Živé slová"]) {
    await press(page, one);
    await expect(element(page)).toBeVisible();
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
  }
  // Words of other programs are shown by an example.
  await expect(element(page)).toContainText("V náhľade je ukážka");
  await press(page, "Zahodiť zmeny");
  await expect(card(page, "Mobil")).toHaveCount(0);
});
