import { test as base, expect, Locator, Page } from "@playwright/test";

/** Whatever the browser complains of fails the test. What a test expects it takes away. */
export const test = base.extend<{ complaints: string[] }>({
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

export type Colour = [number, number, number];
export const RED: Colour = [255, 0, 0];
export const GREEN: Colour = [0, 255, 0];
export const BLUE: Colour = [0, 0, 255];

/** Where on a picture of the whole stage: of all its width and height. */
type Spot = [number, number];
const AT_THE_LEFT: Spot = [0.004, 0.03];

/** The colour of a picture at this spot. */
export async function colour(page: Page, address: string, at = AT_THE_LEFT): Promise<Colour> {
  return page.evaluate(async ({ address, at }) => {
    const picture = await createImageBitmap(await (await fetch(address)).blob());
    const canvas = new OffscreenCanvas(picture.width, picture.height);
    const context = canvas.getContext("2d")!;
    context.drawImage(picture, 0, 0);
    const [x, y] = [at[0] * picture.width, at[1] * picture.height].map(Math.floor);
    const point = context.getImageData(x, y, 1, 1).data;
    return [point[0], point[1], point[2]] as [number, number, number];
  }, { address, at });
}

export async function expectColour(page: Page, address: () => Promise<string>, wanted: Colour, at = AT_THE_LEFT) {
  const isIt = async () => {
    const found = await colour(page, await address(), at);
    return found.every((channel, n) => Math.abs(channel - wanted[n]) < 12);
  };
  await expect.poll(isIt, { timeout: 15_000 }).toBe(true);
}

export const onTheWall = async () => "/api/v1/wall.jpg";
export const preview = (page: Page) => async () =>
  (await page.getByAltText("Náhľad steny").getAttribute("src"))!;

export const state = (page: Page) =>
  page.evaluate(async () => (await fetch("/api/v1/state")).json());

export const card = (page: Page, name: string) => page.locator(".scene", { hasText: name });

/** The stage of the hall is there for every other test. */
export async function standAsInTheHall(page: Page, hall: unknown) {
  const was = (await state(page)).stage;
  const back = await page.request.post("/api/v1/command", { data: { name: "stage", args: { to: hall, was } } });
  expect(back.ok()).toBe(true);
}

/** Drags from one place on a picture to another, both in its own points. */
export async function drag(page: Page, board: Locator, size: number[], from: number[], to: number[]) {
  await board.scrollIntoViewIfNeeded();
  const box = (await board.boundingBox())!;
  const at = ([x, y]: number[]) => [box.x + (x * box.width) / size[0], box.y + (y * box.height) / size[1]] as const;
  await page.mouse.move(...at(from));
  await page.mouse.down();
  await page.mouse.move(...at([(from[0] + to[0]) / 2, (from[1] + to[1]) / 2]));
  await page.mouse.move(...at(to));
  await page.mouse.up();
}
