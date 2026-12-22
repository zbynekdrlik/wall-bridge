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

// A switch takes 3 s here and its status comes with the next push, so the default 5 s are tight.
const SWITCH = { timeout: 10_000 };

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
  await expect(page.locator("#outputs .output")).toHaveCount(5);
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

  // Switching asks first, by name; the headline follows the engine.
  await expect(page.locator("#running")).toHaveText("Beží: SNV");
  await page.locator("#preset-activate").click();
  await expect(page.locator("#preset-question")).toHaveText(`Zapnúť „${name}“? Výstupy na pár sekúnd zhasnú.`);
  await page.locator("#preset-confirm").click();
  await expect(page.locator("#preset-msg")).toHaveText("Preset sa zapína…");
  await expect(page.locator("#running")).toHaveText(`Zapína sa: ${name}`);
  // One switch at a time.
  await expect(page.locator("#preset-activate")).toBeDisabled();
  await expect(page.locator("#preset-save")).toBeDisabled();
  await expect(page.locator("#preset-msg")).toHaveText("Preset je zapnutý.", SWITCH);
  await expect(page.locator("#running")).toHaveText(`Beží: ${name}`, SWITCH);
  await page.reload();
  await expect(page.locator(".preset[aria-pressed=true]")).toContainText(`${name} ● beží`);
  await expect(output(page, 3).getByLabel("Obraz")).toHaveValue("3");
  await expect(output(page, 1).getByLabel("Frekvencia")).toHaveValue("50000");
  await expect(page.getByRole("button", { name: "Zmazať" })).toBeDisabled();

  // Back to SNV, and the test's preset goes.
  await page.locator(".preset", { hasText: "SNV" }).click();
  await page.locator("#preset-activate").click();
  await page.locator("#preset-confirm").click();
  await expect(page.locator(".preset", { hasText: "SNV" })).toContainText("● beží", SWITCH);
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

test("the button shows the numbers of the cards on the running outputs", async ({ page }) => {
  const seen = watch(page);
  await page.goto("/");
  await expect(page.locator("#outputs .output")).toHaveCount(1);
  const press = async () => {
    const [answer] = await Promise.all([
      page.waitForResponse("**/api/outputs/numbers"),
      page.getByRole("button", { name: "Ukázať čísla na výstupoch" }).click(),
    ]);
    return answer;
  };
  const answer = await press();
  expect(answer.status()).toBe(204);
  expect(answer.request().postDataJSON().monitors).toHaveLength(1);
  await expect(page.locator("#preset-msg")).toHaveText("Čísla sa na 5 sekúnd ukážu na zapnutých výstupoch.");
  await expect(page.locator("#preset-msg")).not.toHaveClass(/warn/);
  expect(seen).toEqual([]);

  // Four separate displays while the joined wall runs: none of them can show its number.
  await page.getByRole("button", { name: "+ Nový" }).click();
  await expect(page.locator("#outputs .output")).toHaveCount(5);
  const refused = await press();
  expect(refused.status()).toBe(409);
  expect(refused.request().postDataJSON().monitors).toEqual(
    [...[1, 2, 3, 4].map((i) => `LED000${i}_1C_07E8_${i}`), "OPERATOR_1C_07E8_5"],
  );
  await expect(page.locator("#preset-msg")).toHaveText(
    "Čísla sa neukázali: Žiadny z týchto výstupov teraz nie je zapnutý.",
  );
  await expect(page.locator("#preset-msg")).toHaveClass(/warn/);
  // Chromium itself logs the 409; nothing else may be there.
  expect(seen).toHaveLength(1);
  expect(seen[0]).toContain("409");
});

test("a preset that does not come up leaves the old one running and says why", async ({ page, request }) => {
  const seen = watch(page);
  const name = "Akcia nejde";
  await page.goto("/");
  await page.getByRole("button", { name: "Duplikovať" }).click();
  await page.locator("#preset-name").fill(name);
  await page.locator("#preset-activate").click();
  // Another edit takes the question back.
  await page.locator("#join").click();
  await expect(page.locator("#preset-question")).toHaveCount(0);
  await page.locator("#preset-activate").click();
  await page.locator("#preset-confirm").click();
  const why = "Výstup 1 (LED0001): displej sa nepodarilo získať.";
  await expect(page.locator("#preset-msg")).toHaveText(`Preset sa nezapol: ${why}`, SWITCH);
  await expect(page.locator("#running")).toHaveText("Beží: SNV", SWITCH);
  await expect(page.locator("#not-running")).toHaveText(`Preset „${name}“ sa nezapol, zapnutý ostáva „SNV“. ${why}`);

  // The error waits for the next action; what was done goes after 4 s.
  await page.waitForTimeout(4500);
  await expect(page.locator("#preset-msg")).toHaveText(`Preset sa nezapol: ${why}`);
  await page.getByRole("button", { name: "Zmazať" }).click();
  await expect(page.locator("#preset-msg")).toHaveText("Preset je zmazaný.");
  await page.waitForTimeout(3000);
  await expect(page.locator("#preset-msg")).toHaveText("Preset je zmazaný.");
  await expect(page.locator("#preset-msg")).toHaveText("", { timeout: 2500 });
  expect((await (await request.get("/api/presets")).json()).presets).toHaveLength(1);
  // Chromium itself logs the 409; nothing else may be there.
  expect(seen).toHaveLength(1);
  expect(seen[0]).toContain("409");
});

test("outputs are called by their sockets, the joined wall says what it is made of", async ({ page }) => {
  const seen = watch(page);
  await page.goto("/");
  await expect(output(page, 0)).toContainText("3 × displej 2560 × 1080, spolu 7680 × 1080, 60 Hz");
  await expect(output(page, 0)).toContainText("Obraz prechádza plynulo cez všetky displeje.");
  await page.locator("#join").click();
  await expect(page.locator("#outputs .output strong")).toHaveText([
    "1 · HDMI 1", "2 · DisplayPort 1", "3 · DisplayPort 2", "4 · LED procesor 4", "5 · Monitor operátora",
  ]);
  await expect(output(page, 0)).toContainText("LED procesor 1");
  await expect(output(page, 0)).not.toContainText("Obraz prechádza plynulo");
  expect(seen).toEqual([]);
});

const save = async (page: Page) => {
  await page.locator("#preset-save").click();
  await expect(page.locator("#preset-msg")).toHaveText("Uložené. Výstupy sa nezmenili.");
};
const remove = async (page: Page) => {
  await page.getByRole("button", { name: "Zmazať" }).click();
  await expect(page.locator("#preset-msg")).toHaveText("Preset je zmazaný.");
};
/** The page gets the fixture's inventory as `change` leaves it. */
const inventory = async (page: Page, change: (inv: any) => void) => {
  await page.unroute("**/api/inventory");
  await page.route("**/api/inventory", async (route) => {
    const inv = await (await route.fetch()).json();
    change(inv);
    await route.fulfill({ json: inv });
  });
};

test("an edit of the running preset is saved only when it runs, and is not lost when it does not", async ({ page, request }) => {
  const seen = watch(page);
  await page.goto("/");
  await expect(page.locator(".preset[aria-pressed=true]")).toContainText("SNV ● beží");
  const before = await (await request.get("/api/presets")).json();
  await card(page, "Arena - LED 1").getByRole("button", { name: "Použiť", exact: true }).click();
  await output(page, 0).getByLabel("Obraz").selectOption({ label: "Arena - LED 1 – celý obraz" });
  await page.locator("#preset-save").click();
  await expect(page.locator("#preset-msg")).toContainText("jeho zmena sa uloží až zapnutím");
  await page.locator("#preset-activate").click();
  await page.locator("#preset-confirm").click();
  await expect(page.locator("#preset-msg")).toContainText("Preset sa nezapol: Výstup 1", SWITCH);
  await expect(page.locator("#preset-msg")).toContainText("Tvoja úprava ostala na stránke, nie je uložená.");
  await expect(output(page, 0).getByLabel("Obraz")).toHaveValue("1");
  expect(await (await request.get("/api/presets")).json()).toEqual(before);
  expect(seen).toHaveLength(1);
  expect(seen[0]).toContain("409");
});

test("a save does not drop what another browser saved", async ({ page, request }) => {
  const seen = watch(page);
  const old = await (await request.get("/api/presets")).json();
  let stale = true;
  await page.route("**/api/presets", (route) =>
    stale && route.request().method() === "GET" ? route.fulfill({ json: old }) : route.continue(),
  );
  await page.goto("/");
  await page.getByRole("button", { name: "+ Nový" }).click();
  await page.locator("#preset-name").fill("Moja");
  const theirs = { ...old.presets[0], name: "Cudzia" };
  const put = await request.put("/api/presets", {
    headers: { "X-WallBridge-Edit": "1" },
    data: { base: old.presets, presets: [...old.presets, theirs] },
  });
  expect(put.ok()).toBe(true);
  await page.locator("#preset-name").blur();
  // The page still has the old list when it saves.
  const refused = page.waitForResponse((r) => r.request().method() === "PUT");
  await page.locator("#preset-save").click();
  expect((await refused).status()).toBe(412);
  stale = false;
  await expect(page.locator("#preset-msg")).toContainText("Presety medzitým zmenil niekto iný.");
  await expect(page.locator("#preset-name")).toHaveValue("Moja");
  await expect(page.locator(".preset", { hasText: "Cudzia" })).toHaveCount(1, { timeout: 12_000 });
  await expect(page.locator("#preset-name")).toHaveValue("Moja");
  await save(page);
  const file = await (await request.get("/api/presets")).json();
  expect(file.presets.map((p: { name: string }) => p.name)).toEqual(["SNV", "Cudzia", "Moja"]);
  await remove(page);
  await page.locator(".preset", { hasText: "Cudzia" }).click();
  await remove(page);
  expect(seen).toHaveLength(1);
  expect(seen[0]).toContain("412");
});

test("a preset opened while another is being saved stays the edited one", async ({ page, request }) => {
  const seen = watch(page);
  await page.goto("/");
  await page.getByRole("button", { name: "Duplikovať" }).click();
  await page.locator("#preset-name").fill("Pomalý");
  await page.locator("#preset-name").blur();
  await page.route("**/api/presets", async (route) => {
    if (route.request().method() === "PUT") await new Promise((r) => setTimeout(r, 700));
    await route.continue();
  });
  const saved = page.waitForResponse((r) => r.request().method() === "PUT");
  await page.locator("#preset-save").click();
  await page.locator(".preset", { hasText: "SNV" }).first().click();
  await saved;
  await expect(page.locator("#preset-msg")).toHaveText("Uložené. Výstupy sa nezmenili.");
  await expect(page.locator(".preset[aria-pressed=true]")).toContainText("SNV ● beží");
  await expect(page.locator("#preset-name")).toHaveValue("SNV");
  await save(page);
  const file = await (await request.get("/api/presets")).json();
  expect(file.presets.map((p: { name: string }) => p.name)).toEqual(["SNV", "Pomalý"]);
  await page.locator(".preset", { hasText: "Pomalý" }).click();
  await remove(page);
  expect(seen).toEqual([]);
});

test("a display on the desktop is left out and says how to free it", async ({ page }) => {
  const seen = watch(page);
  await page.goto("/");
  await page.getByRole("button", { name: "+ Nový" }).click();
  const use = (i: number) => output(page, i).getByLabel("Použiť v presete");
  await expect(use(0)).toBeChecked();
  await expect(use(4)).not.toBeChecked();
  await expect(use(4)).toBeDisabled();
  await expect(output(page, 4)).toContainText("Displej je na pracovnej ploche Windows");
  await use(1).uncheck();
  await expect(output(page, 1).getByLabel("Obraz")).toHaveCount(0);
  await inventory(page, (inv) => inv.displays.forEach((d: any) => (d.on_desktop = false)));
  await expect(use(4)).toBeEnabled({ timeout: 12_000 });
  await use(4).check();
  await page.locator("#preset-name").fill("Bez druhého");
  await save(page);
  const file = await (await page.request.get("/api/presets")).json();
  expect(file.presets[1].outputs.map((o: { monitor: string }) => o.monitor.slice(0, 7))).toEqual([
    "LED0001", "LED0003", "LED0004", "OPERATO",
  ]);
  await remove(page);
  expect(seen).toEqual([]);
});

test("the open page follows the displays and senders and keeps the edit", async ({ page }) => {
  const seen = watch(page);
  await page.goto("/");
  await page.getByRole("button", { name: "+ Nový" }).click();
  await card(page, "Arena - 4K").getByRole("button", { name: "Použiť", exact: true }).click();
  await card(page, "Arena - 4K").getByRole("button", { name: "2 × 2" }).click();
  for (let i = 0; i < 4; i++) {
    await output(page, i).getByLabel("Obraz").selectOption({ label: `Arena - 4K – výrez ${i + 1}` });
  }
  // Another venue: other processors, and the 4K Spout is not sent.
  await inventory(page, (inv) => {
    inv.senders = inv.senders.filter((s: any) => s.name !== "Arena - 4K");
    inv.displays = inv.displays.slice(0, 2).map((d: any, i: number) => ({
      ...d, monitor: `NEW${i}`, name: `Nový ${i}`,
    }));
  });
  await expect(page.locator("#fit")).toContainText("Výstupy bez pripojeného displeja: 4", { timeout: 12_000 });
  await expect(page.locator("#outputs .output")).toHaveCount(6);
  await output(page, 0).getByLabel("Displej", { exact: true }).selectOption({ label: "HDMI 1, Nový 0" });
  await expect(output(page, 0)).toContainText("1 · HDMI 1");
  await expect(output(page, 0)).not.toContainText("nie je pripojený");
  await expect(output(page, 0).getByLabel("Obraz")).toHaveValue("0");
  await expect(page.locator("#outputs .output")).toHaveCount(5);
  await expect(page.locator("#fit")).toContainText("Výstupy bez pripojeného displeja: 3");

  // Without the sender nobody knows its size: nothing is cut to a guess.
  const gone = card(page, "Arena - 4K");
  await expect(gone).toContainText("Resolume tento Spout teraz neposiela.");
  await expect(gone.getByRole("button", { name: "2 × 2" })).toHaveCount(0);
  await page.getByLabel("Výrez 4: Šírka").fill("5000");
  await page.getByLabel("Výrez 4: Šírka").blur();
  await expect(page.getByLabel("Výrez 4: Šírka")).toHaveValue("5000");
  await expect(page.locator("#outputs .output").nth(3).getByLabel("Obraz")).toHaveValue("3");
  expect(seen).toEqual([]);
});

test("the displays are read from the card only when the button is pressed", async ({ page }) => {
  const seen = watch(page);
  const reads: string[] = [];
  page.on("request", (r) => {
    if (r.url().endsWith("/api/inventory/displays")) reads.push(r.method());
  });
  await page.goto("/");
  await expect(page.locator("#outputs .output")).toHaveCount(1);
  await expect(page.locator("#outputs-section")).toContainText("obraz na výstupoch pri tom môže raz trhnúť");
  await page.waitForTimeout(6000);
  expect(reads).toEqual([]);
  await page.getByRole("button", { name: "Načítať displeje znova" }).click();
  await expect(page.locator("#preset-msg")).toHaveText("Displeje sú načítané.");
  expect(reads).toEqual(["POST"]);
  expect(seen).toEqual([]);
});
