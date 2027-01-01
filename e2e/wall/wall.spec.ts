import { test as base, expect, Locator, Page } from "@playwright/test";
import { execFileSync } from "child_process";
import { readFileSync, writeFileSync } from "fs";

// The workspace version, as the page must show it (v<semver>).
const version = /\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/s.exec(
  readFileSync(`${__dirname}/../../Cargo.toml`, "utf8"),
)![1];

/** Whatever the browser complains of fails the test. What a test expects it takes away. */
const test = base.extend<{ complaints: string[] }>({
  complaints: [
    async ({ page }, use) => {
      const complaints: string[] = [];
      page.on("console", (m) => {
        if (m.type() === "error" || m.type() === "warning") complaints.push(`${m.type()}: ${m.text()}`);
      });
      page.on("pageerror", (e) => complaints.push(`pageerror: ${e.message}`));
      await use(complaints);
      expect(complaints).toEqual([]);
    },
    { auto: true },
  ],
});

type Colour = [number, number, number];
const RED: Colour = [255, 0, 0];
const GREEN: Colour = [0, 255, 0];
const BLUE: Colour = [0, 0, 255];

/** The colour of a picture at its left edge. */
async function colour(page: Page, address: string): Promise<Colour> {
  return page.evaluate(async (address) => {
    const picture = await createImageBitmap(await (await fetch(address)).blob());
    const canvas = new OffscreenCanvas(picture.width, picture.height);
    const context = canvas.getContext("2d")!;
    context.drawImage(picture, 0, 0);
    const at = context.getImageData(10, 10, 1, 1).data;
    return [at[0], at[1], at[2]] as [number, number, number];
  }, address);
}

async function expectColour(page: Page, address: () => Promise<string>, wanted: Colour) {
  const isIt = async () => {
    const found = await colour(page, await address());
    return found.every((channel, n) => Math.abs(channel - wanted[n]) < 12);
  };
  await expect.poll(isIt, { timeout: 15_000 }).toBe(true);
}

const onTheWall = async () => "/api/v1/wall.jpg";
const preview = (page: Page) => async () =>
  (await page.getByAltText("Náhľad steny").getAttribute("src"))!;

const state = (page: Page) =>
  page.evaluate(async () => (await fetch("/api/v1/state")).json());

const card = (page: Page, name: string) => page.locator(".scene", { hasText: name });

/** Every test prepares for days of its own, far away from each other. */
async function prepareFor(page: Page, day: string) {
  await page.goto("/");
  await page.getByLabel("Deň").fill(day);
}

test("the page shows its version and the next Sunday, and nothing is on the wall", async ({ page }) => {
  await page.goto("/");
  await expect(page.locator("#version")).toHaveText(`v${version}`);
  await expect(page.locator('link[rel="icon"]')).toHaveCount(1);
  const day = await page.getByLabel("Deň").inputValue();
  expect(new Date(`${day}T12:00:00`).getDay()).toBe(0);
  const ahead = (new Date(`${day}T12:00:00`).getTime() - Date.now()) / 86_400_000;
  expect(ahead).toBeGreaterThan(-1);
  expect(ahead).toBeLessThan(7.5);
  await expect(page.getByText(/^nedeľa \d+\. \d+\.$/)).toBeVisible();

  await expect(card(page, "Modrá")).toContainText("bez prípravy");
  await expect(card(page, "Oznamy")).toContainText("nepripravená");
  // The first scene with something to prepare.
  await expect(card(page, "Kázeň")).toHaveAttribute("aria-current", "true");

  await page.getByRole("button", { name: "Naživo" }).click();
  await expect(page.getByText("zatiaľ nič, scénu spustíš tu alebo na Stream Decku")).toBeVisible();
  await expect(page.locator(".scene.live")).toHaveCount(0);
});

test("what is prepared changes the preview, and the wall only when somebody asks for it", async ({ page }) => {
  await prepareFor(page, "2031-03-02");
  await expectColour(page, preview(page), RED);
  const before = await preview(page)();
  await page.getByRole("region", { name: "film", exact: true }).getByRole("button", { name: "green" }).click();
  await expectColour(page, preview(page), GREEN);
  await page.getByLabel("nazov").fill("POKOJ\nA RADOSŤ");
  await expect
    .poll(async () => (await state(page)).days["2031-03-02"])
    .toEqual({ kazen: { film: "green.mov", nazov: "POKOJ\nA RADOSŤ" } });
  expect(await preview(page)()).not.toBe(before);
  await expect(card(page, "Kázeň")).toContainText("pripravená");
  await expect(card(page, "Kázeň")).not.toContainText("nepripravená");
  expect((await state(page)).on).toBeNull();

  // Somebody starts it for that day, as a button of the Stream Deck can.
  const started = await page.request.post("/api/v1/command", {
    data: { name: "start", args: { scene: "kazen", day: "2031-03-02" } },
  });
  expect(started.ok()).toBe(true);
  await page.getByRole("button", { name: "Naživo" }).click();
  await expect(card(page, "Kázeň")).toHaveClass(/live/);
  await expect(card(page, "Kázeň")).toContainText("na stene");
  await expect(page.locator(".caption")).toContainText("príprava: nedeľa 2. 3.");
  await expectColour(page, onTheWall, GREEN);

  // A change waits for a person.
  await page.getByRole("button", { name: "Príprava" }).click();
  await page.getByRole("region", { name: "film", exact: true }).getByRole("button", { name: "red" }).click();
  await expectColour(page, preview(page), RED);
  await page.getByRole("button", { name: "Naživo" }).click();
  const show = page.getByRole("button", { name: "Ukázať zmeny na stene" });
  await expect(show).toBeVisible();
  await expectColour(page, onTheWall, GREEN);
  await show.click();
  await expect(show).toBeHidden();
  await expectColour(page, onTheWall, RED);

  // And a press on a scene is enough for it to be on the wall.
  await card(page, "Modrá").click();
  await expect(card(page, "Modrá")).toHaveClass(/live/);
  await expect(card(page, "Kázeň")).not.toHaveClass(/live/);
  await expectColour(page, onTheWall, BLUE);
  // What the page shows is the wall itself, again and again.
  const wall = page.getByAltText("Stena");
  const address = await wall.getAttribute("src");
  await expect(wall).not.toHaveAttribute("src", address!);
});

test("a wall that somebody turned off says so, and is turned on here", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Naživo" }).click();
  await card(page, "Modrá").click();
  await expectColour(page, onTheWall, BLUE);
  // As dcontroller does it.
  const turned = await page.request.put("/api/state", { data: { state: "off" } });
  expect(turned.status()).toBe(202);
  const off = page.getByText("Stena je vypnutá, nič sa na ňu neposiela.");
  await expect(off).toBeVisible();
  await expect(page.getByAltText("Stena")).toHaveCount(0);
  await expect(page.locator(".scene.live")).toHaveCount(0);
  await page.getByRole("button", { name: "Zapnúť stenu" }).click();
  await expect(off).toBeHidden();
  // With the scene that was there.
  await expect(card(page, "Modrá")).toHaveClass(/live/);
  await expectColour(page, onTheWall, BLUE);
});

test("the content of an earlier day is shown and can be kept", async ({ page }) => {
  await prepareFor(page, "2032-05-02");
  await page.getByLabel("nazov").fill("AMEN");
  await expect(card(page, "Kázeň")).toContainText("pripravená");
  await page.getByLabel("Deň").fill("2032-05-09");
  await expect(card(page, "Kázeň")).toContainText("z minula");
  await expect(page.getByLabel("nazov")).toHaveValue("AMEN");
  await page.getByRole("button", { name: "Nechať ako minule" }).click();
  await expect(card(page, "Kázeň")).toContainText("pripravená");
  await expect(page.getByRole("button", { name: "Nechať ako minule" })).toBeHidden();
  const days = (await state(page)).days;
  expect(days["2032-05-09"].kazen.nazov).toBe("AMEN");
});

test("a film of an earlier day that is taken away cannot be kept, and the page says so", async ({ page }) => {
  // For this page only the red one is there.
  await page.routeWebSocket("**/api/v1/ws", (socket) => {
    const server = socket.connectToServer();
    server.onMessage((message) =>
      socket.send(String(message).replace(/"media":\[[^\]]*\]/, '"media":["red.mov"]')),
    );
  });
  // Before the days of the other tests, so that nothing was chosen earlier.
  const args = { day: "2028-01-02", scene: "kazen", element: "film", value: "green.mov", was: null };
  const chosen = await page.request.post("/api/v1/command", { data: { name: "choose", args } });
  expect(chosen.ok()).toBe(true);
  await prepareFor(page, "2028-01-09");
  await expect(card(page, "Kázeň")).toContainText("chýba film");
  await expect(page.getByText("Vybraný film už v počítači nie je.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Nechať ako minule" })).toBeHidden();
  await page.getByRole("region", { name: "film", exact: true }).getByRole("button", { name: "red" }).click();
  await expect(card(page, "Kázeň")).toContainText("pripravená");
  await expect(page.getByText("Vybraný film už v počítači nie je.")).toBeHidden();
});

/** What another page would ask for. */
async function elsewhere(page: Page, day: string, value: string, was: string | null) {
  const args = { day, scene: "kazen", element: "nazov", value, was };
  const other = await page.request.post("/api/v1/command", { data: { name: "choose", args } });
  expect(other.ok()).toBe(true);
}

test("nobody overwrites anybody else unseen", async ({ page }) => {
  // What the page asks for waits here for as long as this is a list.
  let held: (() => void)[] | null = null;
  await page.routeWebSocket("**/api/v1/ws", (socket) => {
    const server = socket.connectToServer();
    socket.onMessage((message) => {
      const pass = () => server.send(message);
      if (held) held.push(pass);
      else pass();
    });
  });
  await prepareFor(page, "2033-01-02");
  const field = page.getByLabel("nazov");
  const saved = async () => (await state(page)).days["2033-01-02"]?.kazen?.nazov;
  await field.fill("PRVÝ");
  await expect.poll(saved).toBe("PRVÝ");
  // Somebody else changes it while it is written here, and is the first also on a slow computer.
  const waiting: (() => void)[] = (held = []);
  await field.fill("MÔJ");
  await elsewhere(page, "2033-01-02", "CUDZÍ", "PRVÝ");
  held = null;
  waiting.forEach((pass) => pass());
  await expect(page.getByText("„nazov“ medzitým zmenil niekto iný")).toBeVisible();
  await expect(field).toHaveValue("CUDZÍ");
  await page.getByRole("button", { name: "Nechať moje" }).click();
  await expect(field).toHaveValue("MÔJ");
  await expect.poll(saved).toBe("MÔJ");
  // What somebody else changes is seen without anything being done here.
  await elsewhere(page, "2033-01-02", "INÝ", "MÔJ");
  await expect(field).toHaveValue("INÝ");
});

test("what was written is not lost when the program is away", async ({ page, complaints }) => {
  let isAway = false;
  const sockets: { close: () => Promise<void> }[] = [];
  await page.routeWebSocket("**/api/v1/ws", async (socket) => {
    if (isAway) return socket.close();
    socket.connectToServer();
    sockets.push(socket);
  });
  await prepareFor(page, "2035-01-07");
  isAway = true;
  await Promise.all(sockets.map((socket) => socket.close()));
  await expect(page.getByText("Program steny neodpovedá, čo je tu, môže byť staré.")).toBeVisible();
  const field = page.getByLabel("nazov");
  await field.fill("NEZABUDNI");
  await expect(page.getByText("nazov · neuložené")).toBeVisible();
  // Another scene and back.
  await card(page, "Oznamy").click();
  await expect(field).toHaveValue("");
  await card(page, "Kázeň").click();
  await expect(field).toHaveValue("NEZABUDNI");
  isAway = false;
  await expect.poll(async () => (await state(page)).days["2035-01-07"]?.kazen?.nazov, { timeout: 15_000 }).toBe("NEZABUDNI");
  await expect(page.getByText("neuložené")).toBeHidden();
  // The browser itself writes of connections that failed.
  complaints.splice(0);
});

test("a new film comes from the computer of who prepares", async ({ page, complaints }, info) => {
  const [film, none] = [info.outputPath("Veľká zelená.avi"), info.outputPath("zlé.mp4")];
  // Large enough for three parts.
  const green = ["-f", "lavfi", "-i", "color=lime:s=640x360:r=25:d=0.28", "-c:v", "rawvideo", "-pix_fmt", "bgr24"];
  execFileSync(process.env.WALL_FFMPEG ?? "ffmpeg", ["-v", "error", "-y", ...green, film]);
  writeFileSync(none, "no film at all");
  const parts: string[] = [];
  await page.route("**/api/v1/media/*/*/*", async (route) => {
    parts.push(new URL(route.request().url()).pathname.split("/")[5]);
    // The network is away for the second one.
    await (parts.length === 2 ? route.abort() : route.continue());
  });
  await prepareFor(page, "2036-01-06");
  const add = page.getByRole("region", { name: "Pridať film" });
  await add.getByLabel("Pridať film alebo obrázok").setInputFiles([film, none]);
  await expect(add.getByText("Veľká zelená.avi")).toBeVisible();
  await expect(add.getByRole("listitem").filter({ hasText: "zlé.mp4" })).toContainText(
    "V tomto súbore nie je video ani obrázok",
    { timeout: 20_000 },
  );
  const part = 2 * 1024 * 1024;
  expect(parts).toEqual([0, part, part, 2 * part, 0].map(String));
  const films = page.getByRole("region", { name: "film", exact: true });
  await films.getByRole("button", { name: "Veľká zelená" }).click();
  await expect(add.getByText("Veľká zelená.avi")).toBeHidden();
  await expectColour(page, preview(page), GREEN);
  // The browser itself writes of a connection that failed.
  expect(complaints.splice(0)).toHaveLength(1);
});

test("the look is changed for all scenes at once", async ({ page }) => {
  await prepareFor(page, "2034-01-01");
  await page.getByLabel("nazov").fill("SLOVO");
  const style = page.getByRole("group", { name: "nadpis" });
  const before = await preview(page)();
  // As fast as somebody presses.
  for (let n = 0; n < 4; n++) await style.getByRole("button", { name: "Veľkosť: menšie" }).click();
  await expect(style.getByRole("textbox", { name: "Veľkosť" })).toHaveValue("180");
  await style.getByLabel("Farba").fill("#ffcc00");
  await style.getByLabel("Písmo").selectOption({ label: "Druhe" });
  const now = async () => {
    const { size, colour, font } = (await state(page)).look.style.nadpis;
    return { size, colour, font };
  };
  await expect.poll(now).toEqual({ size: 180, colour: "#ffcc00", font: "Druhe.ttf" });
  expect(await preview(page)()).not.toBe(before);
});

test("a page that stays open until the next week prepares for its Sunday", async ({ page, complaints }) => {
  await page.clock.install({ time: new Date("2033-06-01T10:00:00+02:00") });
  await page.goto("/");
  const day = page.getByLabel("Deň");
  await expect(day).toHaveValue("2033-06-05");
  await page.clock.setSystemTime(new Date("2033-06-05T23:00:00+02:00"));
  await page.clock.runFor(120_000);
  await expect(day).toHaveValue("2033-06-05");
  await page.clock.setSystemTime(new Date("2033-06-07T10:00:00+02:00"));
  await page.clock.runFor(120_000);
  await expect(day).toHaveValue("2033-06-12");
  // Who looks at a day before today meant it.
  await day.fill("2033-05-29");
  await page.clock.runFor(120_000);
  await expect(day).toHaveValue("2033-05-29");
  // Minutes pass in a moment here, so the page believes that its line is dead.
  complaints.splice(0);
});

test("it fits a phone", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  await page.goto("/");
  await expect(card(page, "Kázeň")).toBeVisible();
  const wide = () => page.evaluate(() => document.documentElement.scrollWidth);
  expect(await wide()).toBe(375);
  await page.getByRole("button", { name: "Naživo" }).click();
  await expect(page.getByText("Obrazov za sekundu")).toBeVisible();
  expect(await wide()).toBe(375);
});

/** The stage of the hall is there for every other test. */
async function standAsInTheHall(page: Page, hall: unknown) {
  const was = (await state(page)).stage;
  const back = await page.request.post("/api/v1/command", { data: { name: "stage", args: { to: hall, was } } });
  expect(back.ok()).toBe(true);
}

/** Drags from one place on a picture to another, both in its own points. */
async function drag(page: Page, board: Locator, size: number[], from: number[], to: number[]) {
  await board.scrollIntoViewIfNeeded();
  const box = (await board.boundingBox())!;
  const at = ([x, y]: number[]) => [box.x + (x * box.width) / size[0], box.y + (y * box.height) / size[1]] as const;
  await page.mouse.move(...at(from));
  await page.mouse.down();
  await page.mouse.move(...at([(from[0] + to[0]) / 2, (from[1] + to[1]) / 2]));
  await page.mouse.move(...at(to));
  await page.mouse.up();
}

test("a stage is laid out with the mouse and by numbers, and is on the wall when it is saved", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Naživo" }).click();
  await card(page, "Modrá").click();
  await expectColour(page, onTheWall, BLUE);
  const hall = (await state(page)).stage;
  await page.getByRole("button", { name: "Pódium", exact: true }).click();
  const board = page.getByRole("group", { name: "Pódium", exact: true });
  const panel = page.getByRole("region", { name: "Panel" });
  const save = page.getByRole("button", { name: "Uložiť" });
  await expect(save).toBeDisabled();

  // The left screen gets smaller by its numbers, and goes away from the edge with the mouse.
  await board.getByRole("button", { name: "vľavo" }).click();
  await panel.getByLabel("Šírka").first().fill("400");
  await panel.getByLabel("Výška").first().fill("200,5");
  await panel.getByLabel("Výška").first().press("ArrowDown");
  await expect(panel.getByLabel("Výška").first()).toHaveValue("199,5");
  await drag(page, board, [2580, 360], [200, 100], [320, 160]);
  await expect(panel.getByLabel("Zľava").first()).toHaveValue("120");
  await expect(panel.getByLabel("Zhora").first()).toHaveValue("60");
  // Its corner, and then the arrow keys.
  await drag(page, board, [2580, 360], [520, 259.5], [620, 299]);
  await expect(panel.getByLabel("Šírka").first()).toHaveValue("500");
  await board.getByRole("button", { name: "vľavo" }).press("Shift+ArrowRight");
  await expect(panel.getByLabel("Zľava").first()).toHaveValue("130");
  await panel.getByLabel("Meno").fill("krídlo");
  await panel.getByLabel("Nová skupina").fill("boky");
  await panel.getByLabel("Nová skupina").press("Enter");
  await expect(panel.getByRole("button", { name: "boky" })).toHaveAttribute("aria-pressed", "true");
  // One step for one thing that was done.
  const back = page.getByRole("button", { name: "Späť" });
  await back.click();
  await expect(panel.getByRole("button", { name: "boky" })).toHaveCount(0);
  await back.click();
  await expect(panel.getByLabel("Meno")).toHaveValue("vľavo");
  await back.click();
  await expect(panel.getByLabel("Zľava").first()).toHaveValue("120");

  // Nothing of it is on the wall yet.
  expect((await state(page)).stage).toEqual(hall);
  await expectColour(page, onTheWall, BLUE);
  await save.click();
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  const saved = (await state(page)).stage;
  expect(saved.panel[0].place).toEqual([120, 60, 500, 239]);
  // The blue does not begin before it.
  await expectColour(page, onTheWall, [0, 0, 255]);
  await standAsInTheHall(page, hall);
});

test("another output, a preset of Arena and what cannot be", async ({ page }) => {
  await page.goto("/");
  const hall = (await state(page)).stage;
  await page.getByRole("button", { name: "Pódium", exact: true }).click();
  const outputs = page.getByRole("region", { name: "Výstupy" });
  await outputs.getByRole("button", { name: "+ Výstup" }).click();
  const output = outputs.getByRole("group", { name: "Výstup Výstup", exact: true });
  await output.getByLabel("Meno výstupu").fill("LED");
  await page.getByLabel("Šírka pódia").focus();
  const led = outputs.getByRole("group", { name: "Výstup LED", exact: true });
  await expect(led).toBeVisible();

  // A new panel gets its points there too.
  await page.getByRole("button", { name: "+ Panel" }).click();
  const panel = page.getByRole("region", { name: "Panel" });
  await panel.getByRole("group", { name: "Pridať do výstupu" }).getByRole("button", { name: "LED" }).click();
  const points = led.getByRole("group", { name: "Body vo výstupe LED" });
  await drag(page, points, [1920, 1080], [90, 90], [690, 390]);
  const at = panel.getByRole("group", { name: "Výstup LED" });
  // A point of the mouse is several of the output, and how many it is depends on the window.
  const grain = 1920 / (await points.boundingBox())!.width;
  const beside = async (name: string, to: number) => Math.abs(Number(await at.getByLabel(name).inputValue()) - to);
  await expect.poll(() => beside("Zľava", 600)).toBeLessThanOrEqual(grain + 1);
  await expect.poll(() => beside("Zhora", 300)).toBeLessThanOrEqual(grain + 1);

  // A part of it may be beside the output, and that is told. All of it cannot, and then it is not saved.
  const cut = at.getByText("Časť panela je mimo výstupu a nikto ju neuvidí.");
  await expect(cut).toHaveCount(0);
  await at.getByLabel("Zľava").fill("1900");
  await at.getByLabel("Zľava").press("Tab");
  await expect(cut).toBeVisible();
  const wrong = page.getByRole("region", { name: "Takto sa to nedá uložiť" });
  await expect(wrong).toHaveCount(0);
  const save = page.getByRole("button", { name: "Uložiť" });
  await expect(save).toBeEnabled();
  await at.getByLabel("Zľava").fill("1920");
  await at.getByLabel("Zľava").press("Tab");
  await expect(wrong).toContainText("panel „Panel“ je celý mimo výstupu „LED“");
  await expect(save).toBeDisabled();
  await page.getByRole("button", { name: "Späť" }).click();
  await page.getByRole("button", { name: "Späť" }).click();
  await expect(wrong).toHaveCount(0);
  await expect(cut).toHaveCount(0);
  // It hangs on its side, and a little askew.
  await at.getByRole("button", { name: "Otočiť o 90°" }).click();
  const turn = at.getByLabel("Visí otočený (stupne)");
  await expect(turn).toHaveValue("90");
  await turn.press("ArrowDown");
  await turn.fill("89,5");
  await turn.press("Tab");
  await expect(page.getByText("Zmenili sa výstupy, pri uložení stena na chvíľu zhasne.")).toBeVisible();
  await save.click();
  await expect.poll(async () => (await state(page)).stage.output.length).toBe(2);
  const hung = (await state(page)).stage.panel.find((one: { name: string }) => one.name === "Panel");
  expect(hung.to.map((to: { turn?: number }) => to.turn)).toEqual([undefined, 89.5]);
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();

  // Two halves of a composition, which two outputs show.
  const corners = (left: number, right: number) =>
    [[left, 0], [right, 0], [right, 360], [left, 360]].map(([x, y]) => `<v x="${x}" y="${y}" />`).join("");
  const screen = (name: string, from: string) => `<Screen name="${name}"><OutputDevice>
    <OutputDeviceCapture name="DeckLink_SDI 8" /></OutputDevice><layers><Slice uniqueId="1">
    <Params name="Common"><Param name="Name" value="panel ${name}" /></Params>
    <Params name="Input"><ParamChoice name="Input Source" value="0:1" /></Params>
    <InputRect orientation="0">${from}</InputRect><OutputRect orientation="0">${corners(0, 640)}</OutputRect>
    </Slice></layers></Screen>`;
  const preset = `<XmlState name="A"><ScreenSetup name="ScreenSetup">
    <CurrentCompositionTextureSize width="1280" height="360" />
    <screens>${screen("A", corners(0, 640))}${screen("B", corners(640, 1280))}</screens></ScreenSetup></XmlState>`;
  const file = { name: "GOODFEST.xml", mimeType: "text/xml", buffer: Buffer.from(preset) };
  const choose = page.getByLabel("Preset výstupov z Areny");
  await choose.setInputFiles(file);
  const notes = page.getByRole("region", { name: "Z Areny treba skontrolovať" });
  await expect(notes).toContainText("DeckLink_SDI 8");
  const all = page.getByRole("region", { name: "Čo je na pódiu" });
  await expect(all.getByRole("button", { name: "panel B" })).toBeVisible();
  await expect(all.getByLabel("Šírka pódia")).toHaveValue("1280");
  expect((await state(page)).stage.output).toHaveLength(2);
  await page.getByRole("button", { name: "Zahodiť zmeny" }).click();
  await expect(all.getByRole("button", { name: "stred" })).toBeVisible();
  await expect(notes).toHaveCount(0);
  await standAsInTheHall(page, hall);
});

test("a file that is no preset is refused in words", async ({ page, complaints }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Pódium", exact: true }).click();
  const none = { name: "nič.xml", mimeType: "text/xml", buffer: Buffer.from("<a></a>") };
  await page.getByLabel("Preset výstupov z Areny").setInputFiles(none);
  await expect(page.getByText("v súbore nie je žiadny výstup s panelmi")).toBeVisible();
  // The browser itself writes of an answer that is no.
  expect(complaints.splice(0)).toHaveLength(1);
});

test("while the panels show their names every change is on the wall at once", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("button", { name: "Naživo" }).click();
  await card(page, "Modrá").click();
  await expectColour(page, onTheWall, BLUE);
  const hall = (await state(page)).stage;
  await page.getByRole("button", { name: "Pódium", exact: true }).click();
  const names = page.getByRole("button", { name: "Testovací obraz" });
  await names.click();
  await expect(names).toHaveAttribute("aria-pressed", "true");
  const isBlue = async () => {
    const found = await colour(page, "/api/v1/wall.jpg");
    return found.every((channel, n) => Math.abs(channel - BLUE[n]) < 12);
  };
  await expect.poll(isBlue, { timeout: 15_000 }).toBe(false);
  await page.getByRole("region", { name: "Čo je na pódiu" }).getByRole("button", { name: "stred" }).click();
  const panel = page.getByRole("region", { name: "Panel" });
  await panel.getByLabel("Šírka").first().fill("600");
  await panel.getByLabel("Šírka").first().press("Tab");
  await expect.poll(async () => (await state(page)).stage.panel[1].place[2]).toBe(600);
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  await page.getByRole("button", { name: "Späť" }).click();
  await expect.poll(async () => (await state(page)).stage.panel[1].place[2]).toBe(860);
  await names.click();
  await expect(names).toHaveAttribute("aria-pressed", "false");
  // The scene is there again.
  await expectColour(page, onTheWall, BLUE);

  // Somebody else changes the stage while it is laid out here.
  await panel.getByLabel("Meno").fill("môj");
  await panel.getByLabel("Meno").press("Tab");
  const other = structuredClone(hall);
  other.panel[2].name = "cudzí";
  await standAsInTheHall(page, other);
  await page.getByRole("button", { name: "Uložiť" }).click();
  await expect(page.getByText("Pódium medzitým zmenil niekto iný")).toBeVisible();
  await expect(panel.getByLabel("Meno")).toHaveValue("stred");
  await page.getByRole("button", { name: "Nechať moje" }).click();
  await expect.poll(async () => (await state(page)).stage.panel.map((one: { name: string }) => one.name)).toEqual(["vľavo", "môj", "vpravo"]);
  await standAsInTheHall(page, hall);
});

test("the stage fits a phone", async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 700 });
  await page.goto("/");
  await page.getByRole("button", { name: "Pódium", exact: true }).click();
  await page.getByRole("group", { name: "Pódium", exact: true }).getByRole("button", { name: "stred" }).click();
  await expect(page.getByRole("region", { name: "Panel" }).getByLabel("Meno")).toHaveValue("stred");
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(375);
});
