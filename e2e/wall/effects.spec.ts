import { expect, Page } from "@playwright/test";
import { BLUE, Colour, GREEN, RED, colour, expectColour, standAsInTheHall, state, test } from "./tools";

// What an element does with what is under it, and what is done with its picture.

const WHITE: Colour = [255, 255, 255];
const LEFT: [number, number] = [0.1, 0.5];
const RIGHT: [number, number] = [0.9, 0.5];

const part = (page: Page, name: string) => page.getByRole("region", { name, exact: true });
const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const under = (page: Page) => async () => (await page.locator(".top .board image").getAttribute("href"))!;

async function write(page: Page, region: string, name: string, value: string) {
  const field = part(page, region).getByLabel(name, { exact: true });
  await field.fill(value);
  await field.press("Tab");
}

/** A new scene with a green film over all of the stage, and a colour over all of it on that. */
async function colourOverFilm(page: Page, name: string, colour: string) {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", name);
  await press(page, "+ Film");
  await part(page, "Prvok").getByRole("button", { name: "green", exact: true }).click();
  await press(page, "+ Farba");
  await part(page, "Prvok").getByLabel("Farba", { exact: true }).fill(colour);
  await press(page, "Cez celé");
}

async function save(page: Page) {
  await press(page, "Uložiť");
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
}

/** What is on the wall cannot be taken away, and it goes with the next picture. */
async function clear(page: Page) {
  const data = { name: "clear", args: { time: 0 } };
  expect((await page.request.post("/api/v1/command", { data })).ok()).toBe(true);
  await expect.poll(async () => (await state(page)).on).toBeFalsy();
}

async function takeAway(page: Page, name: string) {
  const { key, scene } = (await state(page)).scenes.find((one: { scene: { name: string } }) => one.scene.name === name);
  const data = { name: "change", args: { scenes: { [key]: { was: scene } } } };
  expect((await page.request.post("/api/v1/command", { data })).ok()).toBe(true);
}

const saved = async (page: Page, name: string) =>
  (await state(page)).scenes.find((one: { scene: { name: string } }) => one.scene.name === name).scene.element;

test("a colour mixes with the film under it, and is seen only where its mask is light", async ({ page }) => {
  await colourOverFilm(page, "Miešanie", "#ff0000");
  await expectColour(page, under(page), RED, RIGHT);
  const look = part(page, "Vzhľad prvku");
  const mixing = look.getByLabel("Čo robí s tým, čo je pod ním", { exact: true });
  await mixing.selectOption("pridáva svetlo (Add)");
  await expectColour(page, under(page), [255, 255, 0], RIGHT);
  await mixing.selectOption("stmavuje (Multiply)");
  await expectColour(page, under(page), [0, 0, 0], RIGHT);
  await mixing.selectOption("zakrýva");

  await look.getByLabel("Vidno len tvar iného obrázka (maska)").check();
  await look.getByRole("group", { name: "Maska" }).getByRole("button", { name: "maska", exact: true }).click();
  await expectColour(page, under(page), RED, LEFT);
  await expectColour(page, under(page), GREEN, RIGHT);
  await look.getByLabel("Naopak: vidno ho tam, kde by ho inak nebolo").check();
  await expectColour(page, under(page), GREEN, LEFT);
  await expectColour(page, under(page), RED, RIGHT);
  // What is mirrored is so with its mask.
  await look.getByLabel("Zrkadlovo po šírke").check();
  await expectColour(page, under(page), RED, LEFT);
  await expectColour(page, under(page), GREEN, RIGHT);

  await save(page);
  const [, colour] = await saved(page, "Miešanie");
  expect(colour).toMatchObject({ flip: "across", mask: { file: "maska.png", inverted: true } });
  expect(colour.blend).toBeUndefined();
  await look.getByLabel("Vidno len tvar iného obrázka (maska)").uncheck();
  await expectColour(page, under(page), RED, RIGHT);
  await press(page, "Späť");
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  await takeAway(page, "Miešanie");
});

test("a colour becomes another one, and both can be turned into others", async ({ page }) => {
  await colourOverFilm(page, "Prechod", "#ff0000");
  const one = part(page, "Prvok");
  const look = part(page, "Vzhľad prvku");
  await one.getByRole("button", { name: "Prechod", exact: true }).click();
  await one.getByLabel("Druhá farba", { exact: true }).fill("#00ff00");
  await expectColour(page, under(page), [230, 25, 0], LEFT);
  await expectColour(page, under(page), [25, 230, 0], RIGHT);
  await write(page, "Prvok", "Smer (stupne)", "180");
  await expectColour(page, under(page), [25, 230, 0], LEFT);
  await one.getByRole("button", { name: "Od stredu", exact: true }).click();
  await expectColour(page, under(page), [51, 204, 0], LEFT);
  await expectColour(page, under(page), [51, 204, 0], RIGHT);
  await expectColour(page, under(page), RED, [0.5, 0.5]);
  await expect(one.getByLabel("Smer (stupne)")).toHaveCount(0);

  await one.getByRole("button", { name: "Jedna farba", exact: true }).click();
  await expectColour(page, under(page), RED, LEFT);
  await look.getByRole("slider", { name: "Odtieň" }).fill("120");
  await expectColour(page, under(page), GREEN, LEFT);
  await look.getByRole("slider", { name: "Odtieň" }).fill("0");
  await look.getByRole("slider", { name: "Opačné farby" }).fill("100");
  await expectColour(page, under(page), [0, 255, 255], LEFT);
  await save(page);
  expect((await saved(page, "Prechod"))[1]).toMatchObject({ colour: "#ff0000", paint: { invert: [1, 1, 1] } });
  await takeAway(page, "Prechod");
});

test("a pale colour gets more life", async ({ page }) => {
  await colourOverFilm(page, "Bledá", "#967d64");
  const life = async () => {
    const all = await colour(page, await under(page)(), RIGHT);
    return Math.max(...all) - Math.min(...all);
  };
  await expectColour(page, under(page), [150, 125, 100], RIGHT);
  await part(page, "Vzhľad prvku").getByRole("slider", { name: "Oživiť bledé farby" }).fill("100");
  await expect.poll(life).toBeGreaterThan(62);
  await save(page);
  expect((await saved(page, "Bledá"))[1].paint).toEqual({ vibrance: 1 });
  await takeAway(page, "Bledá");
});

test("words have a time of their own for the next ones, and can go before those come", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", "Slová");
  await write(page, "Scéna", "Prechod (sekundy)", "2");
  await press(page, "+ Farba");
  const one = part(page, "Vzhľad prvku");
  const change = one.getByLabel("Výmena textu (sekundy)", { exact: true });
  const turns = one.getByLabel("Strieda sa po jednom: najprv celé zmizne, až potom príde ďalšie");
  // A colour never becomes another one while its scene is there.
  await expect(turns).not.toBeChecked();
  await expect(change).toHaveCount(0);
  await press(page, "+ Živé slová");
  // As long as the scene takes, until somebody says it.
  await expect(change).toHaveValue("2");
  await write(page, "Vzhľad prvku", "Výmena textu (sekundy)", "0.5");
  await turns.check();
  await save(page);
  const [colour, words] = await saved(page, "Slová");
  expect(words).toMatchObject({ change: 0.5, by_turns: true });
  expect([colour.change, colour.by_turns, words.fade]).toEqual([undefined, undefined, undefined]);
  await takeAway(page, "Slová");
});

test("what is done with a picture is seen at once, each effect with its own numbers", async ({ page }) => {
  await colourOverFilm(page, "Efekty", "#ff0000");
  await press(page, "+ Film");
  await part(page, "Prvok").getByRole("button", { name: "maska", exact: true }).click();
  await press(page, "Cez celé");
  const look = part(page, "Vzhľad prvku");
  const slide = (name: string, to: string) => look.getByRole("slider", { name, exact: true }).fill(to);
  const tick = (name: string) => look.getByLabel(name, { exact: true });
  const BLACK: Colour = [0, 0, 0];
  // The left half of the picture is white and the right one black, and under it all is red.
  await expectColour(page, under(page), BLACK, RIGHT);
  await tick("Tmavé je priehľadné").check();
  await expectColour(page, under(page), WHITE, LEFT);
  await expectColour(page, under(page), RED, RIGHT);
  await slide("Nevidno pri svetle", "90");
  await slide("Celé vidno od svetla", "10");
  await expectColour(page, under(page), RED, LEFT);
  await expectColour(page, under(page), BLACK, RIGHT);
  await tick("Tmavé je priehľadné").uncheck();

  // Light goes over the edge between them, which is as wide as a point of the small picture.
  const BESIDE: [number, number] = [0.525, 0.5];
  const light = async () => (await colour(page, await under(page)(), BESIDE))[0];
  await expectColour(page, under(page), BLACK, BESIDE);
  await tick("Svetlé žiari").check();
  await slide("Žiari od svetla", "0");
  await write(page, "Vzhľad prvku", "Dosah žiary", "300");
  await expect.poll(light).toBeGreaterThan(50);
  await write(page, "Vzhľad prvku", "Sila žiary", "0");
  await expectColour(page, under(page), BLACK, BESIDE);
  await tick("Svetlé žiari").uncheck();
  // Each point of it is the mean of as many others as there are steps, which takes long without a real card.
  await tick("Rozmazať do hrubých bodov").check();
  await write(page, "Vzhľad prvku", "Vzdialenosť bodov", "20");
  await write(page, "Vzhľad prvku", "Body hore a dolu", "0");
  await write(page, "Vzhľad prvku", "Body do strán", "200");
  await expect.poll(light).toBeGreaterThan(50);
  await write(page, "Vzhľad prvku", "Body do strán", "0");
  await expectColour(page, under(page), BLACK, BESIDE);
  await tick("Rozmazať do hrubých bodov").uncheck();

  await tick("Prefarbiť podľa svetla (od najtmavšej po najsvetlejšiu)").check();
  await expectColour(page, under(page), [255, 210, 120], LEFT);
  await look.getByLabel("1. farba", { exact: true }).fill("#00ff00");
  await expectColour(page, under(page), GREEN, RIGHT);
  await tick("Zrno").check();
  await slide("Zrno berie farbu", "100");
  await expect.poll(async () => (await colour(page, await under(page)(), RIGHT))[0]).toBeGreaterThan(50);

  await save(page);
  const { paint } = (await saved(page, "Efekty"))[2];
  expect(paint).toEqual({
    palette: ["#00ff00", "#ffd278"],
    grain: { across: 6, down: 6, grey: 1 },
  });
  await takeAway(page, "Efekty");
});

test("edges become clear or dark, what is blurred goes beyond them, and a shadow has a shadow", async ({ page }) => {
  await colourOverFilm(page, "Okraje", "#ff0000");
  const look = part(page, "Vzhľad prvku");
  const slide = (name: string, to: string) => look.getByRole("slider", { name, exact: true }).fill(to);
  const CORNER: [number, number] = [0.01, 0.05];
  await look.getByLabel("Stmaviť okraje").check();
  await slide("Končí", "100");
  await slide("Ako veľmi", "100");
  await expectColour(page, under(page), [0, 0, 0], CORNER);
  await look.getByLabel("Ide popri stranách, nie v ovále").check();
  await slide("Zaoblenie rohov", "80");
  await look.getByLabel("Okraje sú priehľadné, nie čierne").check();
  await expectColour(page, under(page), GREEN, CORNER);
  await expectColour(page, under(page), RED, [0.5, 0.5]);

  const spills = look.getByLabel("Čo je rozmazané, ide aj za okraj");
  await expect(spills).toHaveCount(0);
  await write(page, "Vzhľad prvku", "Rozmazanie", "20");
  await spills.check();

  const second = look.getByLabel("Druhý tieň, pod oboma", { exact: true });
  await expect(second).toHaveCount(0);
  await look.getByLabel("Tieň", { exact: true }).check();
  await second.check();
  const down = look.getByRole("group", { name: "Ako padá druhý tieň" }).getByLabel("Tieň nadol");
  await down.fill("30");
  await down.press("Tab");
  await save(page);
  const { paint } = (await saved(page, "Okraje"))[1];
  expect(paint).toMatchObject({
    blur: 20,
    spills: true,
    vignette: { from: 0.4, to: 1, share: 1, clears: true, corners: 0.8 },
    shadow: { down: 6 },
    second_shadow: { down: 30 },
  });
  await takeAway(page, "Okraje");
});

test("a light goes round on a picture, and goes with its movement", async ({ page }) => {
  await colourOverFilm(page, "Obieha", "#ff0000");
  const look = part(page, "Vzhľad prvku");
  const slide = (name: string, to: string) => look.getByRole("slider", { name, exact: true }).fill(to);
  await look.getByLabel("Svetlo obieha dookola").check();
  await expect(page.getByLabel("Čo sa hýbe").locator("option:checked")).toHaveText("Obiehanie svetla");
  await slide("Stopa za hranou", "50");
  await slide("Svetla aj mimo stopy", "20");
  // At the beginning the edge is to the right: just before it is the end of its trail, and behind it all is seen.
  await expectColour(page, under(page), [51, 0, 0], [0.75, 0.55]);
  await expect.poll(async () => (await colour(page, await under(page)(), [0.95, 0.47]))[0]).toBeGreaterThan(200);
  await save(page);
  const one = (await saved(page, "Obieha"))[1];
  expect(one.paint).toEqual({ sweep: { trail: 0.5, least: 0.2 } });
  expect(one.move).toEqual([{ of: "sweep_turn", from: 0, to: 360, time: 10 }]);
  await look.getByLabel("Svetlo obieha dookola").uncheck();
  await expectColour(page, under(page), RED, [0.75, 0.55]);
  await save(page);
  expect((await saved(page, "Obieha"))[1].move).toBeUndefined();
  await takeAway(page, "Obieha");
});

test("a shape has its form, its colour and its outline, and something of it is always seen", async ({ page }) => {
  await colourOverFilm(page, "Tvary", "#ff0000");
  await press(page, "+ Tvar");
  const one = part(page, "Prvok");
  await one.getByLabel("Farba", { exact: true }).fill("#0000ff");
  await press(page, "Cez celé");
  const CORNER: [number, number] = [0.01, 0.05];
  await expectColour(page, under(page), BLUE, CORNER);
  await one.getByRole("button", { name: "Kruh alebo elipsa", exact: true }).click();
  await expectColour(page, under(page), RED, CORNER);
  await expectColour(page, under(page), BLUE, [0.5, 0.5]);

  // Without its colour it gets an outline, because nobody would see it.
  await expect(one.getByLabel("Farba obrysu", { exact: true })).toHaveCount(0);
  await one.getByLabel("Vyplnený farbou").uncheck();
  await expectColour(page, under(page), RED, [0.5, 0.5]);
  await one.getByLabel("Farba obrysu", { exact: true }).fill("#00ff00");
  await write(page, "Prvok", "Hrúbka obrysu", "100");
  await expectColour(page, under(page), GREEN, [0.5, 0.15]);
  await expectColour(page, under(page), RED, [0.5, 0.5]);

  const round = one.getByLabel("Zaoblenie rohov", { exact: true });
  await expect(round).toHaveCount(0);
  await one.getByRole("button", { name: "Obdĺžnik", exact: true }).click();
  await write(page, "Prvok", "Zaoblenie rohov", "40");
  await write(page, "Prvok", "Rozstrapkaný okraj", "12");
  await save(page);
  const outline = { width: 100, colour: "#00ff00" };
  expect((await saved(page, "Tvary"))[2].shape).toEqual({ form: "box", round: 40, rough: 12, outline });
  await takeAway(page, "Tvary");
});

test("a mask that covers all of it hides nothing", async ({ page }) => {
  await colourOverFilm(page, "Plná maska", "#ff0000");
  const look = part(page, "Vzhľad prvku");
  await look.getByLabel("Vidno len tvar iného obrázka (maska)").check();
  const mask = look.getByRole("group", { name: "Maska" });
  await mask.getByRole("button", { name: "maska", exact: true }).click();
  await expectColour(page, under(page), GREEN, RIGHT);
  await mask.getByRole("button", { name: "Vidno ho, kde maska nie je priehľadná" }).click();
  await expectColour(page, under(page), RED, RIGHT);
  await save(page);
  expect((await saved(page, "Plná maska"))[1].mask).toEqual({ file: "maska.png", by: "cover" });
  await takeAway(page, "Plná maska");
});

/** Two wings that look at each other. */
test("a part of an arrangement is as in a mirror", async ({ page }) => {
  await page.goto("/");
  const { stage: hall } = await state(page);
  await press(page, "Pódium");
  await press(page, "+ Rozloženie");
  const one = part(page, "Rozloženie");
  const on = one.getByRole("group", { name: "Na čom je táto časť" });
  await one.getByLabel("Film na ukážku").selectOption("maska.png");
  await on.getByRole("button", { name: "vľavo" }).click();
  await press(page, "+ Časť");
  await on.getByRole("button", { name: "vpravo" }).click();
  await on.getByRole("button", { name: "stred" }).click();
  const [outer, inner]: [number, number][] = [[0.95, 0.5], [0.72, 0.5]];
  await expectColour(page, under(page), WHITE, inner);
  await expectColour(page, under(page), [0, 0, 0], outer);
  await one.getByLabel("Zrkadlovo po šírke").check();
  await expectColour(page, under(page), [0, 0, 0], inner);
  await expectColour(page, under(page), WHITE, outer);
  // The other part is as it was.
  await expectColour(page, under(page), WHITE, [0.05, 0.5]);
  await save(page);
  const { arrangement } = (await state(page)).stage;
  expect(arrangement.at(-1).part).toEqual([{ on: ["vľavo"] }, { on: ["vpravo"], flip: "across" }]);
  await standAsInTheHall(page, hall);
});

test("the camera of the network is chosen by its name, and is on the wall", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", "Kamera");
  await press(page, "+ Živý obraz");
  await press(page, "Cez celé");
  const element = part(page, "Prvok");
  await press(page, "Sieť (NDI)");
  // Without a name there is nothing to save.
  await expect(page.getByText("chýba meno zdroja v sieti")).toBeVisible();
  const senders = element.getByRole("group", { name: "Kto v sieti vysiela" });
  await expect(senders.getByRole("button")).toHaveText(["KAMERA (stred)"]);
  await write(page, "Prvok", "Meno zdroja v sieti", "KAMERA (vľavo)");
  await expect(element.getByRole("status")).toHaveText("Zdroj s týmto menom teraz v sieti nevysiela.");
  const camera = senders.getByRole("button", { name: "KAMERA (stred)" });
  await expect(camera).toHaveAttribute("aria-pressed", "false");
  await camera.click();
  await expect(camera).toHaveAttribute("aria-pressed", "true");
  await expect(element.getByLabel("Meno zdroja v sieti")).toHaveValue("KAMERA (stred)");
  await expect(element.getByRole("status")).toHaveText("Vyber, kto v sieti vysiela, alebo napíš celé meno.");
  await save(page);
  expect((await saved(page, "Kamera"))[0].ndi).toBe("KAMERA (stred)");

  await press(page, "Naživo");
  await page.getByRole("button", { name: /^Kamera/ }).click();
  await expectColour(page, async () => `/api/v1/wall.jpg?at=${Date.now()}`, GREEN, RIGHT);
  await clear(page);
  await takeAway(page, "Kamera");
});

test("an element moves by itself, in the picture of who makes it and on the wall", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", "Pohyb");
  await write(page, "Scéna", "Prechod (sekundy)", "0");
  await press(page, "+ Farba");
  await press(page, "Cez celé");
  await part(page, "Prvok").getByLabel("Farba", { exact: true }).fill("#00ff00");
  await press(page, "+ Pohyb");
  const move = page.getByRole("group", { name: "1. pohyb" });
  await expect(move.getByLabel("Od", { exact: true })).toHaveValue("30");
  // Only what this one has can move.
  await expect(move.getByLabel("Čo sa hýbe").locator("option")).toHaveCount(11);
  await move.getByLabel("Čo sa hýbe").selectOption("Doprava a doľava");
  await move.getByRole("button", { name: "Raz" }).click();
  await write(page, "Prvok", "Od", "0");
  await write(page, "Prvok", "Do", "2580");
  await write(page, "Prvok", "Za (sekundy)", "1,5");
  await move.getByLabel("Pomaly sa rozbehne aj zastaví").uncheck();
  // It stays where it lies, until somebody wants to see how it goes.
  const BLACK: Colour = [0, 0, 0];
  await expectColour(page, under(page), GREEN, LEFT);
  await press(page, "Ukázať pohyb");
  await expectColour(page, under(page), BLACK, RIGHT);
  await press(page, "Zastaviť");
  await expectColour(page, under(page), GREEN, RIGHT);
  await save(page);
  const [element] = await saved(page, "Pohyb");
  expect(element.move).toEqual([{ of: "right", from: 0, to: 2580, time: 1.5, how: "once" }]);

  await press(page, "Naživo");
  await page.getByRole("button", { name: /^Pohyb/ }).click();
  await expectColour(page, async () => `/api/v1/wall.jpg?at=${Date.now()}`, BLACK, RIGHT);
  await clear(page);
  await takeAway(page, "Pohyb");
});

test("a move can wait and jump on its way", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", "Kroky");
  await press(page, "+ Farba");
  await press(page, "+ Pohyb");
  const move = page.getByRole("group", { name: "1. pohyb" });
  for (const at of [1, 2, 3]) {
    await move.getByRole("button", { name: "+ Krok" }).click();
    await expect(move.getByRole("group", { name: `${at}. krok` })).toBeVisible();
  }
  await move.getByRole("button", { name: "− Krok" }).click();
  await expect(move.getByRole("group", { name: "3. krok" })).toHaveCount(0);
  const step = (at: number, name: string) => move.getByRole("group", { name: `${at}. krok` }).getByLabel(name);
  const type = async (at: number, name: string, value: string) => {
    await step(at, name).fill(value);
    await step(at, name).press("Tab");
  };
  // One never comes before the one it follows, and nothing goes further than to the end.
  await type(2, "V čase (%)", "10");
  await expect(step(2, "V čase (%)")).toHaveValue("25");
  await type(2, "Prešiel (%)", "130");
  await expect(step(2, "Prešiel (%)")).toHaveValue("100");
  await save(page);
  const [element] = await saved(page, "Kroky");
  expect(element.move[0].path).toEqual([
    [0.25, 0],
    [0.25, 1],
  ]);
  await takeAway(page, "Kroky");
});

test("of a picture that is cropped the rest fills its place", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", "Orezanie");
  await press(page, "+ Film");
  await part(page, "Prvok").getByRole("button", { name: "maska", exact: true }).click();
  await press(page, "Cez celé");
  // Its left half is white.
  const BLACK: Colour = [0, 0, 0];
  await expectColour(page, under(page), BLACK, RIGHT);
  await write(page, "Vzhľad prvku", "Z pravej", "60");
  await expectColour(page, under(page), WHITE, RIGHT);
  // Something of it has to stay.
  await write(page, "Vzhľad prvku", "Z ľavej", "70");
  await expect(part(page, "Vzhľad prvku").getByLabel("Z ľavej", { exact: true })).toHaveValue("39");
  await write(page, "Vzhľad prvku", "Z ľavej", "0");
  await save(page);
  const [element] = await saved(page, "Orezanie");
  expect(element.crop.map((side: number) => Math.round(side * 100))).toEqual([0, 0, 60, 0]);
  await takeAway(page, "Orezanie");
});

test("a film plays as somebody wants it, and goes when it has ended", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await write(page, "Scéna", "Meno scény", "Prehrávanie");
  await write(page, "Scéna", "Prechod (sekundy)", "0");
  await press(page, "+ Film");
  const film = part(page, "Prvok");
  // A picture does not play.
  await film.getByRole("button", { name: "maska", exact: true }).click();
  await expect(film.getByLabel("Rýchlosť (%)")).toHaveCount(0);
  await film.getByRole("button", { name: "green", exact: true }).click();
  await press(page, "Cez celé");
  await write(page, "Prvok", "Rýchlosť (%)", "0");
  await expect(film.getByText("Stojí na prvom obrázku.")).toBeVisible();
  await write(page, "Prvok", "Rýchlosť (%)", "2000");
  await expect(film.getByLabel("Rýchlosť (%)")).toHaveValue("1000");
  await film.getByLabel("Hrá z neho len časť").check();
  // Its end never comes before its beginning.
  await write(page, "Prvok", "Od (sekundy)", "7");
  await expect(film.getByLabel("Do (sekundy)")).toHaveValue("7");
  await film.getByLabel("Hrá z neho len časť").uncheck();
  await press(page, "Tam a späť");
  await press(page, "Zmizne");
  await expectColour(page, under(page), GREEN, RIGHT);
  await save(page);
  const [element] = await saved(page, "Prehrávanie");
  expect(element.play).toEqual({ speed: 10, way: "there_and_back", end: "goes" });

  await press(page, "Naživo");
  await page.getByRole("button", { name: /^Prehrávanie/ }).click();
  await expectColour(page, async () => `/api/v1/wall.jpg?at=${Date.now()}`, [0, 0, 0], RIGHT);
  await expect.poll(async () => (await state(page)).on).toBeTruthy();
  await clear(page);
  await takeAway(page, "Prehrávanie");
});

test("a move that is not wanted any more goes away", async ({ page }) => {
  await page.goto("/");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await press(page, "+ Farba");
  await expect(page.getByRole("button", { name: "Ukázať pohyb" })).toHaveCount(0);
  await press(page, "+ Pohyb");
  await press(page, "+ Pohyb");
  const first = page.getByRole("group", { name: "1. pohyb" });
  const second = page.getByRole("group", { name: "2. pohyb" });
  // The next one begins with something that does not move yet.
  await expect(second.getByLabel("Čo sa hýbe")).toHaveValue("Veľkosť");
  await first.getByRole("button", { name: "Odstrániť pohyb" }).click();
  await expect(second).toHaveCount(0);
  await expect(first.getByLabel("Čo sa hýbe")).toHaveValue("Veľkosť");
  await expect(first.getByLabel("Do", { exact: true })).toHaveValue("110");
  await press(page, "Zahodiť zmeny");
});
