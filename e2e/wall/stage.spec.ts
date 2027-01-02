import { expect, Page } from "@playwright/test";
import { execFileSync } from "child_process";
import { Colour, GREEN, RED, drag, expectColour, onTheWall, standAsInTheHall, state, test } from "./tools";

const WHOLE = [2580, 360];
const BLACK: Colour = [0, 0, 0];

const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const part = (page: Page, name: string) => page.getByRole("region", { name, exact: true });

/** The picture that lies under the boxes. */
const under = (page: Page) => async () => (await page.locator(".top .board image").getAttribute("href"))!;

async function write(page: Page, name: string, field: string, value: string) {
  await part(page, name).getByLabel(field, { exact: true }).fill(value);
  await part(page, name).getByLabel(field, { exact: true }).press("Tab");
}

async function save(page: Page) {
  await press(page, "Uložiť");
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
}

test("a film is twice on the stage, and the scenes know the arrangement by its name", async ({ page }) => {
  await page.goto("/");
  const { stage: hall, scenes } = await state(page);
  const red = scenes.find((one: { key: string }) => one.key === "oznamy").scene;
  await press(page, "Pódium");
  await press(page, "+ Rozloženie");
  const one = part(page, "Rozloženie");
  const on = one.getByRole("group", { name: "Na čom je táto časť" });
  await write(page, "Rozloženie", "Meno", "dva razy");
  await one.getByLabel("Film na ukážku").selectOption("red.mov");
  await expectColour(page, under(page), RED);
  await on.getByRole("button", { name: "vľavo" }).click();
  await expectColour(page, under(page), BLACK, [0.9, 0.5]);
  await press(page, "+ Časť");
  // A new part is where nothing was, and lies over all that it is on.
  await expect(on.getByRole("button", { name: "stred" })).toHaveAttribute("aria-pressed", "true");
  await on.getByRole("button", { name: "vpravo" }).click();
  await on.getByRole("button", { name: "stred" }).click();
  await expectColour(page, under(page), BLACK, [0.5, 0.5]);
  await expectColour(page, under(page), RED, [0.9, 0.5]);
  const board = page.getByRole("group", { name: "Rozloženie na pódiu" });
  await expect(board.getByRole("button")).toHaveCount(2);

  // It goes with the mouse once somebody says so, also beside the stage.
  await drag(page, board, WHOLE, [2150, 180], [2250, 180]);
  await one.getByRole("button", { name: "Voľne" }).click();
  await expect(one.getByLabel("Zľava")).toHaveValue("1720");
  await drag(page, board, WHOLE, [2150, 180], [2450, 180]);
  await expect.poll(async () => Number(await one.getByLabel("Zľava").inputValue())).toBeGreaterThan(1950);
  await expectColour(page, under(page), BLACK, [0.7, 0.5]);
  // Who presses beside all of it stays here, and a press on the other part takes that.
  await drag(page, board, WHOLE, [1290, 180], [1290, 180]);
  await expect(one).toBeVisible();
  await drag(page, board, WHOLE, [200, 180], [200, 180]);
  await expect(on.getByRole("button", { name: "vľavo" })).toHaveAttribute("aria-pressed", "true");
  await save(page);

  // A scene takes it by its name.
  await press(page, "Scény");
  await page.locator(".scene", { hasText: "Oznamy" }).click();
  await part(page, "Prvky").getByRole("button", { name: /^film/ }).click();
  await part(page, "Prvok").getByRole("button", { name: "Rozloženie" }).click();
  await expect(part(page, "Prvok").getByLabel("Rozloženie", { exact: true })).toHaveValue("dva razy");
  await expect(part(page, "Prvok").getByText("Na čom ho vidno")).toHaveCount(0);
  await expectColour(page, under(page), BLACK, [0.7, 0.5]);
  await expectColour(page, under(page), RED, [0.1, 0.5]);
  await save(page);
  const lies = async () => {
    const all = (await state(page)).scenes;
    return all.find((one: { key: string }) => one.key === "oznamy").scene.element[0].arranged;
  };
  expect(await lies()).toBe("dva razy");

  // It gets another name on the stage, and is the same for the scene.
  await press(page, "Pódium");
  await expect(one.getByText("Používajú ho scény: Oznamy.")).toBeVisible();
  await write(page, "Rozloženie", "Meno", "krídla");
  await expect(one.getByText("Používajú ho scény: Oznamy.")).toBeVisible();
  await save(page);
  expect(await lies()).toBe("krídla");

  const now = (await state(page)).scenes.find((one: { key: string }) => one.key === "oznamy").scene;
  const data = { name: "change", args: { scenes: { oznamy: { to: red, was: now } } } };
  expect((await page.request.post("/api/v1/command", { data })).ok()).toBe(true);
  await expect(one.getByText("Používajú ho scény")).toHaveCount(0);
  await press(page, "Kópia");
  await expect(one.getByLabel("Meno")).toHaveValue("krídla kópia");
  await press(page, "Odobrať časť");
  await expect(board.getByRole("button")).toHaveCount(1);
  await press(page, "Odstrániť");
  await press(page, "Naozaj odstrániť");
  await expect(one).toHaveCount(0);
  await expect(part(page, "Čo je na pódiu").getByRole("button", { name: /rozloženie/ })).toHaveCount(1);
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  await standAsInTheHall(page, hall);
});

test("panels are laid out over a photo of the stage, which no panel shows", async ({ page }, info) => {
  const photo = info.outputPath("hala.png");
  const half = ["-f", "lavfi", "-i", "color=lime:s=400x400,drawbox=x=0:y=0:w=400:h=200:color=red:t=fill"];
  const ffmpeg = process.env.WALL_FFMPEG ?? "ffmpeg";
  execFileSync(ffmpeg, ["-v", "error", "-y", ...half, "-frames:v", "1", "-pix_fmt", "rgb24", photo]);
  await page.goto("/");
  const hall = (await state(page)).stage;
  await press(page, "Pódium");
  const one = part(page, "Fotka pódia");
  await one.getByLabel("Pridať fotku pódia").setInputFiles(photo);
  const which = one.getByLabel("Fotka alebo nákres");
  await expect(which.getByRole("option", { name: "hala" })).toHaveCount(1, { timeout: 20_000 });
  await which.selectOption("hala.png");
  // It fills the stage, which is wide and low: only its middle is seen.
  await expectColour(page, under(page), GREEN, [0.5, 0.9]);
  const board = page.getByRole("group", { name: "Pódium", exact: true });
  await expect(board.getByRole("button")).toHaveCount(3);

  // It is larger than the stage, and goes with the mouse.
  await one.getByLabel("Cez celé pódium").uncheck();
  await write(page, "Fotka pódia", "Výška", "2580");
  await write(page, "Fotka pódia", "Zhora", "-180");
  await press(page, "Vidieť aj mimo steny");
  await expect(board.getByRole("button", { name: "Fotka pódia" })).toHaveAttribute("aria-pressed", "true");
  const view = async () => (await board.getAttribute("viewBox"))!.split(" ").map(Number);
  /** Where on the screen this spot of the stage is. */
  const at = async (x: number, y: number) => {
    const [left, top, width, height] = await view();
    const box = (await board.boundingBox())!;
    const grain = Math.max(width / box.width, height / box.height);
    return [
      box.x + box.width / 2 + (x - left - width / 2) / grain,
      box.y + box.height / 2 + (y - top - height / 2) / grain,
    ] as const;
  };
  const wide = await view();
  expect([wide[0] < 0, wide[1] < -180, wide[1] + wide[3] > 2400]).toEqual([true, true, true]);
  await page.mouse.move(...(await at(1290, 1500)));
  await page.mouse.down();
  await page.mouse.move(...(await at(1290, 1000)));
  // What is under the mouse stays there while it goes.
  expect(await view()).toEqual(wide);
  await page.mouse.move(...(await at(1290, 500)));
  await page.mouse.up();
  const beside = async () => Math.abs(Number(await one.getByLabel("Zhora").inputValue()) + 1180);
  await expect.poll(beside).toBeLessThan(10);
  expect(await view()).not.toEqual(wide);
  // A press takes the panel that is in front of it.
  await page.mouse.click(...(await at(1290, 180)));
  await expect(part(page, "Panel").getByLabel("Meno")).toHaveValue("stred");
  await one.getByLabel("Jas").fill("40");
  await save(page);
  const { backdrop } = (await state(page)).stage;
  expect([backdrop.file, backdrop.brightness]).toEqual(["hala.png", 0.4]);
  expect(backdrop.place.slice(2)).toEqual([2580, 2580]);
  await which.selectOption("");
  await expect(page.locator(".top .board image")).toHaveCount(0);
  await save(page);
  expect((await state(page)).stage.backdrop).toBeUndefined();
  await standAsInTheHall(page, hall);
});

test("a panel and an output get colours of their own, and the wall goes on", async ({ page }) => {
  await page.goto("/");
  const { stage: hall } = await state(page);
  await command(page, "start", { scene: "oznamy" });
  await expectColour(page, onTheWall, RED);
  await press(page, "Pódium");
  await part(page, "Čo je na pódiu").getByRole("button", { name: /^stred/ }).click();
  const panel = part(page, "Panel");
  await expect(panel.getByRole("button", { name: "Farby bez zmeny" })).toHaveCount(0);
  await panel.getByLabel("Zelená").fill("60");
  await panel.getByLabel("Jas").fill("50");
  // The outputs are the same ones, so nothing goes dark.
  await expect(page.getByText("stena na chvíľu zhasne")).toHaveCount(0);
  await save(page);
  await expectColour(page, onTheWall, [128, 77, 0], [0.5, 0.5]);
  await expectColour(page, onTheWall, RED);

  // An output changes what comes of all its panels.
  const output = page.getByRole("group", { name: "Výstup stena" }).last();
  await output.getByText("Farby výstupu").click();
  await output.getByLabel("Modrá").fill("100");
  await output.getByLabel("Kontrast").fill("50");
  await expect(page.getByText("stena na chvíľu zhasne")).toHaveCount(0);
  await save(page);
  await expectColour(page, onTheWall, [191, 64, 255]);
  await expectColour(page, onTheWall, [128, 102, 255], [0.5, 0.5]);
  const now = (await state(page)).stage;
  expect(now.panel[1].tone).toEqual({ brightness: 0.5, colour: [0, 0.6, 0] });
  expect(now.output[0].tone).toEqual({ contrast: 0.5, colour: [0, 0, 1] });

  await panel.getByRole("button", { name: "Farby bez zmeny" }).click();
  await expect(panel.getByLabel("Zelená")).toHaveValue("0");
  await output.getByRole("button", { name: "Farby bez zmeny" }).click();
  await save(page);
  await expectColour(page, onTheWall, RED, [0.5, 0.5]);
  expect((await state(page)).stage).toEqual(hall);
});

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
  // Nobody else is there, so nobody was faster.
  await press(page, "Scény");
  await save(page);
  expect(await oznamy(page)).toMatchObject({ fade: 3, element: [{ on: ["krídlo"] }, {}] });
  await back(page, hall, scene);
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
  expect((await oznamy(page)).element[0].on).toEqual(["vľavo"]);
  expect((await state(page)).troubles).toEqual([]);
  await expectColour(page, onTheWall, RED);
  await back(page, hall, scene);
});
