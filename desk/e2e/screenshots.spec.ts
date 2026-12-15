// The README's and the docs' screenshots, light and dark, from Stadtwerke Musterstadt
// (seed 1, Stichtag 02.11.2026) and imsys's example states (`just gateway-example`):
// `just screenshots`. A plan's Aufträge come from the demo after `just rehearsal`
// (NAMEPLATE_DEMO_URL). Skipped unless asked for.

import { mkdirSync, readFileSync } from "node:fs";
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
  for (const query of ["befund:überfällig", "frist:2027", "frist:2028"]) {
    let cursor = "";
    for (let page = 0; page < 5; page += 1) {
      const p = await (
        await request.get(`/api/v1/devices?q=${encodeURIComponent(query)}&limit=200${cursor}`)
      ).json();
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

test("a lot as a countdown", async ({ page }) => {
  await page.goto("/lose");
  await page.evaluate(() =>
    localStorage.setItem("nameplate.lots", JSON.stringify({ land: "NW", capacity: 60 })),
  );
  await page.goto("/lose");
  await shoot(page, "lots");
  await page
    .getByRole("region", { name: /Rettbar/ })
    .getByRole("row")
    .nth(1)
    .getByRole("link")
    .click();
  await expect(page.getByText("Spätester sicherer Prüfbeginn")).toBeVisible();
  await shoot(page, "lot");
});

test("findings", async ({ page }) => {
  await page.goto("/befunde");
  await shoot(page, "findings");
});

// Needs `just gateway-example` after `just serve`: imsys's three states.
test("gateways, and one on its device", async ({ page, request }) => {
  await page.goto("/gateways");
  await expect(page.getByRole("row").nth(1)).toBeVisible();
  await shoot(page, "gateways");
  const { items } = await (await request.get("/api/v1/gateways")).json();
  // The one that hears a meter shows the most: a certificate ending, a meter from elsewhere.
  const known = items.find(
    (g: { device?: { id: string } | null; meters: unknown[] }) => g.device && g.meters.length,
  );
  if (!known) throw new Error("no gateway on a device: run `just gateway-example` first");
  await page.goto(`/geraet/${known.device.id}`);
  const operation = page.getByRole("region", { name: "Betrieb (imsys)" });
  await operation.evaluate((e) =>
    window.scrollTo(0, e.getBoundingClientRect().top + window.scrollY - 96),
  );
  await shoot(page, "device-gateway");
});

test("devices, a query", async ({ page }) => {
  await page.goto(`/geraete?q=${encodeURIComponent("frist:2027 ist:eingebaut -hersteller:EMH")}`);
  await shoot(page, "devices");
});

test("devices, a refused query", async ({ page }) => {
  await page.goto(`/geraete?q=${encodeURIComponent("frsit:2027 sparte:gas")}`);
  await page.getByRole("button", { name: "Wie frage ich?" }).click();
  await shoot(page, "devices-refused");
});

test("a plan, drafted with a second capacity beside it", async ({ page }) => {
  await page.goto("/plaene/neu");
  await page.getByLabel("Titel").fill("Gaszähler 2027");
  await page.getByLabel("Welche Geräte").fill("frist:2027 sparte:gas");
  await page.getByLabel("Besuche je Monat").fill("250");
  await page.getByLabel("Zum Vergleich").fill("150");
  await page.keyboard.press("Tab");
  await expect(page.getByRole("row", { name: /150 im Monat/ }).first()).toBeVisible();
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
  await shoot(page, "plan");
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

test("import preview", async ({ page }) => {
  await page.goto("/abgleich");
  const csv = resolve(
    import.meta.dirname,
    "../../crates/nameplate-core/tests/golden/import/standard/input.csv",
  );
  await page.locator('input[type="file"]').setInputFiles({
    name: "zaehlerliste.csv",
    mimeType: "text/csv",
    buffer: readFileSync(csv),
  });
  await expect(page.getByRole("region", { name: "Abgewiesene Zeilen" })).toBeVisible();
  await page
    .locator(".preview")
    .evaluate((e) => window.scrollTo(0, e.getBoundingClientRect().top + window.scrollY - 72));
  await shoot(page, "import");
});

// A plan's Aufträge as they came back from fieldlink: `just demo && just rehearsal`.
test.describe("in the demo", () => {
  test.skip(
    !process.env.NAMEPLATE_DEMO_URL,
    "NAMEPLATE_DEMO_URL=http://127.0.0.1:8080 after `just rehearsal`",
  );
  test.use({ baseURL: process.env.NAMEPLATE_DEMO_URL ?? "http://127.0.0.1:8080" });

  test("a plan's Aufträge", async ({ page, request }) => {
    const { items } = await (await request.get("/api/v1/plans")).json();
    const plan = items.find((p: { state: string }) => p.state === "committed");
    if (!plan) throw new Error("no committed plan: run `just rehearsal` first");
    await page.goto(`/plaene/${plan.id}`);
    const work = page.getByRole("region", { name: "Aufträge", exact: true });
    await expect(work.getByRole("row").nth(1)).toBeVisible();
    await work.evaluate((e) =>
      window.scrollTo(0, e.getBoundingClientRect().top + window.scrollY - 72),
    );
    await shoot(page, "plan-work");
  });
});

// KI-Vorschläge, from the reference stand-in (`just serve-ai`, NAMEPLATE_AI_URL).
test.describe("with the reference model", () => {
  test.use({ baseURL: process.env.NAMEPLATE_AI_URL ?? "http://127.0.0.1:8081" });
  const evals = resolve(import.meta.dirname, "../../evals");

  test("a question as chips", async ({ page }) => {
    await page.goto("/geraete");
    await page
      .getByRole("searchbox", { name: "Abfrage" })
      .fill("Gaszähler, deren Frist 2027 endet");
    await page.getByRole("button", { name: /Fragen/ }).click();
    await expect(page.getByRole("region", { name: "KI-Vorschlag" })).toBeVisible();
    await shoot(page, "ai-question");
  });

  test("a plate against the register", async ({ page }) => {
    await page.goto("/geraet/G-0011686");
    await page
      .locator('input[type="file"]')
      .setInputFiles(resolve(evals, "nameplates/img/nameplates-001.png"));
    const note = page.getByRole("region", { name: "Typenschild prüfen" });
    await expect(note).toContainText("weicht ab");
    await note.getByRole("textbox", { name: "Dein Kürzel" }).fill("mk");
    await page
      .locator(".ai-propose")
      .first()
      .evaluate((e) => window.scrollTo(0, e.getBoundingClientRect().top + window.scrollY - 96));
    await shoot(page, "ai-plate");
  });
});
