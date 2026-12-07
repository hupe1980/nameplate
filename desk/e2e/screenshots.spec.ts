// The README's and the docs' screenshots, light and dark, from Stadtwerke Musterstadt
// (seed 1, Stichtag 02.11.2026): `just screenshots`. Skipped unless asked for.

import { mkdirSync } from "node:fs";
import { resolve } from "node:path";
import { type APIRequestContext, expect, type Page, test } from "@playwright/test";

const out =
  process.env.NAMEPLATE_SHOTS_DIR ?? resolve(import.meta.dirname, "../../site/static/screenshots");

test.skip(!process.env.NAMEPLATE_SCREENSHOTS, "NAMEPLATE_SCREENSHOTS=1 takes them");
test.describe.configure({ mode: "serial" });

/** A device worth showing: installed, with a corrected fact in its life; overdue if possible. */
async function showcase(request: APIRequestContext): Promise<string> {
  const corrected = async (device: string) => {
    const d = await (await request.get(`/api/v1/devices/${device}`)).json();
    return d.history.some((h: { correction?: unknown }) => h.correction);
  };
  let first: string | undefined;
  for (const query of ["overdue=true", "year=2027", "year=2028"]) {
    let cursor = "";
    for (let page = 0; page < 5; page += 1) {
      const p = await (await request.get(`/api/v1/due?${query}&limit=200${cursor}`)).json();
      for (const item of p.items) {
        if (!item.place) continue;
        first ??= item.device;
        if (await corrected(item.device)) return item.device;
      }
      if (!p.next_cursor) break;
      cursor = `&cursor=${p.next_cursor}`;
    }
  }
  if (!first) throw new Error("no installed device in Musterstadt");
  return first;
}

async function shoot(page: Page, name: string) {
  await page.waitForLoadState("networkidle");
  await expect(page.locator(".skeleton")).toHaveCount(0);
  for (const scheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme: scheme, reducedMotion: "reduce" });
    await page.screenshot({ path: `${out}/${name}-${scheme}.png`, fullPage: false });
  }
}

test.beforeAll(() => mkdirSync(out, { recursive: true }));

test.use({ viewport: { width: 1360, height: 900 }, deviceScaleFactor: 2 });

test("horizon", async ({ page }) => {
  await page.goto("/");
  await shoot(page, "horizon");
});

test("due list, overdue", async ({ page }) => {
  await page.goto("/faellig?overdue=true");
  await shoot(page, "due");
});

test("device, and as it was known at its first recording", async ({ page, request }) => {
  const key = await showcase(request);
  await page.goto(`/geraet/${key}`);
  await shoot(page, "device");
  await page.getByRole("heading", { name: "Lebenslauf" }).scrollIntoViewIfNeeded();
  await shoot(page, "device-life");
  await page.getByRole("slider").focus();
  await page.keyboard.press("Home");
  await page.keyboard.press("ArrowRight");
  await page.getByRole("slider").blur();
  await expect(page).toHaveURL(/known_at=/);
  await page.evaluate(() => window.scrollTo(0, 0));
  await shoot(page, "device-travel");
});

test("command palette", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox").fill("DE9999");
  await shoot(page, "palette");
});

test.describe("phone", () => {
  test.use({
    viewport: { width: 390, height: 844 },
    deviceScaleFactor: 3,
    isMobile: true,
    hasTouch: true,
  });
  test("device on a phone", async ({ page, request }) => {
    await page.goto(`/geraet/${await showcase(request)}`);
    await shoot(page, "phone-device");
  });
});
