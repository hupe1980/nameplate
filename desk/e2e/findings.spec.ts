// Befunde and the query, as a planner uses them against Stadtwerke Musterstadt: the inbox
// lists every check, a Befund leads to its devices, a query is typed, read back as chips,
// narrowed and widened, and a query nameplated cannot read is refused where it fails.

import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

async function axe(page: Page) {
  for (const colorScheme of ["light", "dark"] as const) {
    await page.emulateMedia({ colorScheme });
    const r = await new AxeBuilder({ page: page as never })
      .withTags(["wcag2a", "wcag2aa", "wcag21aa", "wcag22aa"])
      .analyze();
    expect(
      r.violations.map(
        (v) => `${colorScheme} ${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`,
      ),
    ).toEqual([]);
  }
}

test.beforeEach(({ page }) => {
  page.on("dialog", (d) => {
    throw new Error(`dialog: ${d.message()}`);
  });
  page.on("pageerror", (e) => {
    throw e;
  });
});

const terms = (page: Page) => page.getByRole("grid", { name: "Bedingungen" }).getByRole("row");

test("the inbox lists all fourteen checks and leads to the devices of one", async ({ page }) => {
  await page.goto("/befunde");
  await expect(page.getByRole("heading", { level: 1, name: "Befunde" })).toBeVisible();
  // [004-befunde/SR-007] Every check is listed, also one that finds nothing; none can be hidden.
  await expect(page.locator(".inbox > li")).toHaveCount(14);
  await expect(
    page.getByRole("heading", { level: 2, name: /nach Ablauf der Eichfrist/ }),
  ).toBeVisible();
  await expect(page.getByRole("button", { name: /ausblenden|erledigt|schließen/i })).toHaveCount(0);
  await axe(page);

  await page
    .getByRole("button", { name: /^Regel: MessEG § 37/ })
    .first()
    .click();
  await expect(page.locator(".rule blockquote").first()).toBeVisible();

  await page
    .getByRole("link", { name: /Geräte zeigen/ })
    .first()
    .click();
  await expect(page).toHaveURL(/\/geraete\?q=befund%3A/);
  await expect(terms(page)).toHaveCount(1);
  await page.getByRole("region", { name: "Gefundene Geräte" }).getByRole("link").first().click();
  await expect(page.getByRole("heading", { level: 2, name: "Befunde" })).toBeVisible();
  await axe(page);
});

test("the horizon shows the gravest Befunde first", async ({ page }) => {
  await page.goto("/");
  const strip = page.getByRole("region", { name: "Befunde am Stichtag" });
  await expect(strip.getByRole("link")).not.toHaveCount(0);
  await strip.getByRole("link", { name: "Alle Befunde →" }).click();
  await expect(page).toHaveURL(/\/befunde/);
});

test("a query is typed, read back as chips and narrowed by the keyboard", async ({ page }) => {
  await page.goto("/geraete");
  const field = page.getByRole("searchbox", { name: "Abfrage" });
  await field.fill("frist:2027 ist:eingebaut -hersteller:EMH");
  await field.press("Enter");
  await expect(page).toHaveURL(/q=frist%3A2027/);
  await expect(terms(page)).toHaveCount(3);
  await expect(page.getByText("nicht Hersteller EMH")).toBeVisible();
  await expect(page.getByRole("status")).toContainText("angezeigt");
  await axe(page);

  await page.getByRole("button", { name: "Bedingung nicht Hersteller EMH entfernen" }).click();
  await expect(terms(page)).toHaveCount(2);
  await expect(page).not.toHaveURL(/hersteller/);
  await expect(field).toHaveValue("frist:2027 ist:eingebaut");

  await page.getByRole("button", { name: "Alle entfernen" }).click();
  await expect(page).not.toHaveURL(/q=/);
});

test("a refused query names the place it fails and offers the near word", async ({ page }) => {
  await page.goto(`/geraete?q=${encodeURIComponent("sparte:gas frsit:2027")}`);
  const refusal = page.getByRole("alert");
  // [004-befunde/SR-001] Refused as a whole, with the position; no list of a guess.
  await expect(refusal).toContainText("Stelle 12");
  await expect(refusal.locator("mark")).toHaveText("frsit");
  await expect(page.getByRole("region", { name: "Gefundene Geräte" })).toHaveCount(0);
  await expect(page.getByRole("searchbox", { name: "Abfrage" })).toHaveAttribute(
    "aria-describedby",
    /query-refusal/,
  );
  await axe(page);
  await refusal.getByRole("button", { name: "Meintest du „frist“?" }).click();
  await expect(page).toHaveURL(/q=sparte%3Agas\+frist%3A2027|q=sparte%3Agas%20frist%3A2027/);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(terms(page)).toHaveCount(2);
});

test("the help's examples are queries", async ({ page }) => {
  await page.goto("/geraete");
  await page.getByRole("button", { name: "Wie frage ich?" }).click();
  await page.getByRole("link", { name: "befund:überfällig" }).click();
  await expect(page).toHaveURL(/q=befund%3A%C3%BCberf%C3%A4llig/);
  await expect(terms(page)).toHaveCount(1);
});

test("⌘K with a colon finds devices by query", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox").fill("befund:bald");
  await expect(page.getByRole("menuitem", { name: /Geräte finden/ })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/\/geraete\?q=befund%3Abald/);
});

test("markup in a query is shown as text, in a chip and in a refusal", async ({ page }) => {
  // [004-befunde/SR-006] What the planner typed comes back from nameplated and is shown
  // literally: no element is created, no script runs.
  const hostile = `<img src=x onerror="window.__pwned=1">`;
  for (const q of [hostile, `${hostile}:x`]) {
    await page.goto(`/geraete?q=${encodeURIComponent(q)}`);
    await expect(page.getByRole("searchbox", { name: "Abfrage" })).toHaveValue(q);
    await expect(page.locator("main").getByText("<img", { exact: false }).first()).toBeVisible();
    await expect(page.locator("main img")).toHaveCount(0);
    expect(await page.evaluate(() => (window as { __pwned?: number }).__pwned)).toBeUndefined();
  }
});
