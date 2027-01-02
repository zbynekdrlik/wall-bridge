import { expect, Page } from "@playwright/test";
import { BLUE, GREEN, card, expectColour, onTheWall, state, test } from "./tools";

const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const region = (page: Page, name: string) => page.getByRole("region", { name, exact: true });
const show = (page: Page, name: string) => page.getByRole("group", { name, exact: true });
const which = (page: Page) => page.getByRole("button", { name: /^Predstavenie: / });
const elsewhere = (page: Page) => page.getByText("Čo sa robí tu, na stene nevidno.");

/** What a show says of itself. */
const told = async (page: Page, key: string) =>
  (await page.request.get(`/show/${key}/api/v1/state`)).json();

async function command(page: Page, key: string, name: string, args: object) {
  const answer = await page.request.post(`/show/${key}/api/v1/command`, { data: { name, args } });
  expect(answer.ok()).toBe(true);
}

/** Another test may have left the wall to its show. */
test.beforeEach(async ({ page }) => {
  if ((await told(page, "sala")).wall !== "sala") await command(page, "sala", "take", {});
});

async function make(page: Page, name: string, how: "Kópia tohto" | "Prázdne") {
  await which(page).click();
  await page.getByLabel("Ako sa bude volať").fill(name);
  await press(page, how);
  await expect(show(page, name)).toBeVisible();
  await expect(page.getByLabel("Ako sa bude volať")).toHaveValue("");
}

test("an event gets a show of its own, and the wall when somebody gives it to it", async ({ page }) => {
  await page.goto("/");
  await expect(page).toHaveURL(/\/show\/sala\/$/);
  await expect(which(page)).toHaveText("Predstavenie: Sála");
  await expect(elsewhere(page)).toHaveCount(0);
  await press(page, "Naživo");
  await card(page, "Modrá").click();
  await expectColour(page, onTheWall, BLUE);

  await make(page, "Goodfest 2027", "Kópia tohto");
  await expect(show(page, "Sála")).toContainText("Otvorené");
  await expect(show(page, "Sála")).toContainText("Na stene");
  await show(page, "Goodfest 2027").getByRole("link", { name: "Otvoriť" }).click();
  await expect(page).toHaveURL(/\/show\/goodfest-2027\/$/);
  await expect(which(page)).toHaveText("Predstavenie: Goodfest 2027");
  await expect(elsewhere(page)).toContainText("Na stene je predstavenie „Sála“.");

  // The scene is changed only here, and no button of the scenes leads to the wall.
  await press(page, "Scény");
  await card(page, "Modrá").click();
  await region(page, "Prvky").getByRole("button").first().click();
  await region(page, "Prvok").getByLabel("Farba", { exact: true }).fill("#00ff00");
  await expect(page.getByText("Neuložené zmeny")).toBeVisible();
  await press(page, "Uložiť");
  await expect(page.getByText("Neuložené zmeny")).toBeHidden();
  await expect(page.getByRole("button", { name: "Dať na stenu", exact: true })).toBeDisabled();
  const colours = async (key: string) => {
    const scenes: { key: string; scene: { element: { colour: string }[] } }[] = (await told(page, key)).scenes;
    return scenes.find((one) => one.key === "modra")!.scene.element[0].colour;
  };
  expect([await colours("goodfest-2027"), await colours("sala")]).toEqual(["#00ff00", "#0000ff"]);
  const still = card(page, "Modrá").locator("img");
  await expectColour(page, async () => (await still.getAttribute("src"))!, GREEN);
  await press(page, "Pódium");
  await expect(page.getByRole("button", { name: "Testovací obraz" })).toBeDisabled();
  await expectColour(page, onTheWall, BLUE);

  await press(page, "Naživo");
  await expect(page.locator(".scene")).toHaveCount(0);
  await press(page, "Dať predstavenie na stenu");
  expect((await state(page)).wall).toBe("sala");
  await press(page, "Naozaj dať na stenu");
  await expect(card(page, "Modrá")).toBeVisible();
  await expect(elsewhere(page)).toHaveCount(0);
  await card(page, "Modrá").click();
  await expectColour(page, onTheWall, GREEN);

  // Who opens the page gets to the one on the wall. The other one is a step away.
  await page.goto("/");
  await expect(which(page)).toHaveText("Predstavenie: Goodfest 2027");
  await which(page).click();
  await show(page, "Sála").getByRole("link", { name: "Otvoriť" }).click();
  await expect(which(page)).toHaveText("Predstavenie: Sála");
  await which(page).click();
  await press(page, "Dať predstavenie na stenu");
  await press(page, "Naozaj dať na stenu");
  // It comes back with what it had.
  await expectColour(page, onTheWall, BLUE);
  await expect(show(page, "Sála")).toContainText("Na stene");
});

test("shows are called as people want, and put away when nobody needs them", async ({ page }) => {
  await page.goto("/");
  await make(page, "Koncert", "Prázdne");
  const names = region(page, "Predstavenia").getByLabel("Meno predstavenia");
  const row = region(page, "Predstavenia").locator(".layer", { has: show(page, "Koncert") });
  const name = row.getByLabel("Meno predstavenia");
  await name.fill("sála");
  await name.press("Tab");
  await expect(page.getByText("Predstavenie „Sála“ už je", { exact: true })).toBeVisible();
  await expect(names.last()).toHaveValue("Koncert");
  await page.getByLabel("Ako sa bude volať").fill("KONCERT ");
  await expect(page.getByText("Predstavenie „Koncert“ už je.")).toBeVisible();
  await expect(page.getByRole("button", { name: "Prázdne" })).toBeDisabled();
  await page.getByLabel("Ako sa bude volať").fill("");
  await name.fill("Vianočný koncert");
  await name.press("Tab");
  await expect(show(page, "Vianočný koncert")).toBeVisible();

  // That of the hall is always there.
  await expect(show(page, "Sála").getByRole("button")).toHaveCount(0);
  await show(page, "Vianočný koncert").getByRole("button", { name: "Odložiť" }).click();
  const away = region(page, "Odložené");
  await expect(away.getByLabel("Meno predstavenia")).toHaveValue("Vianočný koncert");
  await expect(region(page, "Predstavenia").getByRole("group", { name: "Vianočný koncert" })).toHaveCount(0);
  await away.getByRole("button", { name: "Vrátiť" }).click();
  await expect(away).toHaveCount(0);
  await expect(region(page, "Predstavenia").getByRole("group", { name: "Vianočný koncert" })).toBeVisible();

  // It has no scenes, and who opens it can make some.
  await show(page, "Vianočný koncert").getByRole("link", { name: "Otvoriť" }).click();
  await expect(which(page)).toHaveText("Predstavenie: Vianočný koncert");
  await expect(page.locator(".scene")).toHaveCount(0);
});

test("who leaves the page with something that is not saved is asked", async ({ page }) => {
  await page.goto("/");
  await make(page, "Iné", "Prázdne");
  await press(page, "Scény");
  await press(page, "+ Nová scéna");
  await expect(page.getByText("Neuložené zmeny")).toBeVisible();
  await which(page).click();
  const asked = page.waitForEvent("dialog");
  const click = show(page, "Iné").getByRole("link", { name: "Otvoriť" }).click({ noWaitAfter: true });
  const dialog = await asked;
  expect(dialog.type()).toBe("beforeunload");
  await dialog.dismiss();
  await click;
  await press(page, "Scény");
  await expect(page.getByText("Neuložené zmeny")).toBeVisible();
  await expect(which(page)).toHaveText("Predstavenie: Sála");
});
