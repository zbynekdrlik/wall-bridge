import { test as base, expect, Page } from "@playwright/test";
import { spawn, ChildProcess } from "child_process";
import { createInterface } from "readline";

// The overview of the card's sockets (#47). Each test has a fixture of its own, because the venue
// changes the running preset; a line on its standard input changes the venue.
const FIXTURE = `${process.env.CARGO_TARGET_DIR ?? `${__dirname}/../../target`}/debug/examples/dashboard_fixture`;

const test = base.extend<{ open: (venue: string) => Promise<ChildProcess>; seen: string[] }>({
  open: async ({ page }, use) => {
    const running: ChildProcess[] = [];
    await use(async (venue) => {
      const p = spawn(FIXTURE, ["0", "ok", venue], { stdio: ["pipe", "pipe", "inherit"] });
      running.push(p);
      const port = await new Promise<string>((resolve, reject) => {
        p.once("error", reject);
        p.once("exit", (code) => reject(new Error(`fixture ended: ${code}`)));
        createInterface(p.stdout!).on("line", (l) => {
          const m = /^listening on (\d+)$/.exec(l);
          if (m) resolve(m[1]);
        });
      });
      await page.goto(`http://127.0.0.1:${port}/`);
      return p;
    });
    // The page first, or it would log the lost connection.
    await page.close();
    running.forEach((p) => p.kill());
  },
  // What the console said; every test ends with none.
  seen: [
    async ({ page }, use) => {
      const seen: string[] = [];
      page.on("console", (m) => {
        if (m.type() === "error" || m.type() === "warning") seen.push(`${m.type()}: ${m.text()}`);
      });
      page.on("pageerror", (e) => seen.push(`pageerror: ${e.message}`));
      await use(seen);
      expect(seen).toEqual([]);
    },
    { auto: true },
  ],
});

const card = (page: Page, i: number) => page.locator("#sockets .card").nth(i);
const facts = (page: Page, i: number) => card(page, i).locator("dd");
const titles = (page: Page) => page.locator("#sockets .card strong");
const SOCKETS = ["HDMI 1", "DisplayPort 1", "DisplayPort 2", "DisplayPort 3"];

test("the joined wall: every socket, its display and its part of the picture", async ({ page, open }) => {
  await open("snv");
  await expect(page.locator("#sockets-sum")).toHaveText("Pripojené 3 zo 4");
  await expect(page.locator("#sockets-sum")).toHaveClass("ok");
  await expect(titles(page)).toHaveText(SOCKETS);
  await expect(card(page, 1)).toContainText("pripojený");
  await expect(card(page, 1)).toContainText("LG ULTRAWIDE");
  await expect(facts(page, 1)).toHaveText([
    "2560 × 1080, 60 Hz", "2560 × 1080, 100 Hz", "spojená stena, 1. zľava", "Arena - Screen 2",
  ]);
  await expect(facts(page, 0).nth(2)).toHaveText("spojená stena, 3. zľava");
  await expect(card(page, 0).locator("svg")).toHaveAttribute("viewBox", "0 0 7680 1080");
  await expect(card(page, 0).locator("rect")).toHaveAttribute("x", "5120");
  await expect(card(page, 0).locator("rect")).toHaveAttribute("width", "2560");
  await expect(card(page, 3)).toContainText("voľný");
  await expect(card(page, 3)).toContainText("Nič nie je zapojené, alebo je displej vypnutý.");
  await expect(facts(page, 3)).toHaveCount(0);
});

test("a panel of the joined wall that is not there is marked at its socket", async ({ page, open }) => {
  await open("missing");
  await expect(page.locator("#sockets-sum")).toHaveText("Pripojené 3 zo 4, 1 displej chýba");
  await expect(page.locator("#sockets-sum")).toHaveClass("failed");
  await expect(titles(page)).toHaveText(SOCKETS);
  await expect(page.locator("#sockets .card.miss")).toHaveCount(1);
  await expect(card(page, 2)).toHaveClass(/miss/);
  // It was not seen since the start, so nobody knows its name.
  await expect(card(page, 2)).toContainText("V presete SNV tu má byť displej (spojená stena, 2. zľava).");
  await expect(facts(page, 2)).toHaveCount(0);
  await expect(facts(page, 3)).toHaveText([
    "1920 × 1080, 50 Hz", "1920 × 1080, 60 Hz", "plocha Windows", "nie je z wall-bridge",
  ]);
});

test("four separate outputs show their slices, the preset page calls the sockets the same", async ({ page, open }) => {
  await open("event");
  await expect(page.locator("#sockets-sum")).toHaveText("Pripojené 4 zo 4");
  await expect(card(page, 0)).toContainText("LED procesor 3");
  await expect(facts(page, 0)).toHaveText([
    "1920 × 1080, 50 Hz", "1920 × 1080, 60 Hz", "výstup presetu", "Arena - 4K",
  ]);
  const at = async (i: number) => {
    const slice = card(page, i).locator("rect");
    return [await slice.getAttribute("x"), await slice.getAttribute("y")];
  };
  expect(await Promise.all([1, 2, 0, 3].map(at))).toEqual([
    ["0", "0"], ["1920", "0"], ["0", "1080"], ["1920", "1080"],
  ]);
  await page.locator("#join").click();
  await expect(page.locator("#outputs .output strong")).toHaveText([
    "1 · DisplayPort 1", "2 · DisplayPort 2", "3 · HDMI 1", "4 · DisplayPort 3", "5 · Monitor operátora",
  ]);
});

test("a card that does not answer is said, without cards", async ({ page, open }) => {
  await open("fails");
  await expect(page.locator("#sockets-sum")).toHaveText("Karta NVIDIA neodpovedá, zásuvky sa nedajú zistiť.");
  await expect(page.locator("#sockets-sum")).toHaveClass("failed");
  await expect(page.locator("#sockets .card")).toHaveCount(0);
});

test("a pulled cable and a failed read appear by themselves", async ({ page, open }) => {
  const fixture = await open("snv");
  await expect(page.locator("#sockets-sum")).toHaveText("Pripojené 3 zo 4");
  // The page asks every 5 s.
  const answer = (text: string) =>
    page.waitForResponse(async (r) => r.url().endsWith("/api/sockets") && (await r.text()).includes(text));
  const pulled = answer('"missing":{');
  fixture.stdin!.write("missing\n");
  await pulled;
  await expect(card(page, 2)).toContainText("V presete SNV tu má byť LG ULTRAWIDE (spojená stena, 2. zľava).");
  await expect(page.locator("#sockets-sum")).toHaveText("Pripojené 3 zo 4, 1 displej chýba");
  const failed = answer('"answers":false');
  fixture.stdin!.write("fails\n");
  await failed;
  await expect(page.locator("#sockets .card")).toHaveCount(0);
  const back = answer('"answers":true');
  fixture.stdin!.write("snv\n");
  await back;
  await expect(page.locator("#sockets-sum")).toHaveText("Pripojené 3 zo 4");
});
