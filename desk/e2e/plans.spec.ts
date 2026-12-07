// Pläne: a draft is typed with the keyboard, its preview computed as you type, a scenario
// taken, the draft saved and committed. A committed plan writes to the shared register, so
// its scope is narrow and its capacity leaves no device late. The title is text: markup in it is shown literally and runs nothing.
// [005-plaene/SR-006] [008-auftraege/SR-009]

import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

const HOSTILE = `<img src=x onerror="window.__pwned=1">`;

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

test("a draft is previewed, a scenario taken, saved and committed", async ({ page }) => {
  await page.goto("/plaene");
  await expect(page.getByRole("heading", { level: 1, name: "Pläne" })).toBeVisible();
  await axe(page);
  await page.getByRole("link", { name: "Neuer Plan" }).first().click();
  await expect(page).toHaveURL(/\/plaene\/neu/);

  const title = `E2E ${Date.now()} ${HOSTILE}`;
  await page.getByLabel("Titel").fill(title);
  await page.getByLabel("Welche Geräte").fill("zeile:5.6 frist:2027");
  await page.getByLabel("Besuche je Monat").fill("400");
  await page.keyboard.press("Tab");

  // The scope read back as chips; removing one narrows the field.
  await expect(page.getByRole("grid", { name: "Bedingungen" }).getByRole("row")).toHaveCount(2);
  const preview = page.getByRole("region", { name: "Vorschau" });
  await expect(preview.getByRole("heading", { name: "Szenarien" })).toBeVisible();
  await expect(preview.getByRole("status")).toHaveText(/So fällt der Plan/);
  await axe(page);

  // Taking the separate scenario turns bundling off.
  const bundle = page.getByRole("switch", { name: /Ein Besuch je Gebäude/ });
  await expect(bundle).toBeChecked();
  await preview
    .getByRole("row", { name: /getrennt/ })
    .getByRole("button", { name: "Übernehmen" })
    .click();
  await expect(bundle).not.toBeChecked();
  await bundle.press("Space");
  await expect(bundle).toBeChecked();

  await page.getByRole("button", { name: "Als Entwurf speichern" }).click();
  await expect(page).toHaveURL(/\/plaene\/[0-9a-f-]{36}/);
  await page.getByLabel("Dein Kürzel").fill("e2e");
  await page.getByRole("button", { name: "Festschreiben" }).click();
  await expect(page).toHaveURL(/\/plaene\/P-\d+/);

  const heading = page.getByRole("heading", { level: 1 });
  await expect(heading).toContainText(HOSTILE);
  await expect(page.locator('img[src="x"]')).toHaveCount(0);
  expect(await page.evaluate(() => (window as { __pwned?: number }).__pwned)).toBeUndefined();
  await expect(page.getByRole("heading", { name: "Wellen" })).toBeVisible();
  await axe(page);

  // Its Aufträge: built, shown, not sent (no NAMEPLATE_WORK_URL); one opens in a drawer.
  const work = page.getByRole("region", { name: "Aufträge", exact: true });
  await expect(work.getByText("Schattenbetrieb: nichts wird gesendet.")).toBeVisible();
  await work.getByRole("radio", { name: /bereit/ }).click();
  await expect(work.getByRole("radio", { name: /bereit/ })).toBeChecked();
  await work.getByRole("button", { name: /^Auftrag nameplate:plan\/P-\d+\/0001/ }).click();
  const drawer = page.getByRole("dialog");
  await expect(drawer.getByRole("heading", { name: /P-\d+\/0001/ })).toBeVisible();
  await expect(drawer.getByText("Noch keine Rückmeldung aus dem Feld.")).toBeVisible();
  await drawer.getByText("Auftrag als JSON").click();
  await expect(drawer.locator("pre")).toContainText('"profile": "work-request@1"');
  await axe(page);
  await page.keyboard.press("Escape");
  await expect(drawer).toHaveCount(0);

  const number = (page.url().match(/P-\d+/) ?? [""])[0];
  await page
    .getByRole("main")
    .getByRole("link", { name: /^[\d.]+ \/ [\d.]+ Geräte$/ })
    .click();
  await expect(page).toHaveURL(new RegExp(`q=plan%3A${number}`));
  // The plan column shows each device's next open visit, which may belong to an older plan.
  await expect(
    page.getByRole("region", { name: "Gefundene Geräte" }).getByRole("link", { name: /^P-\d+ · / }),
  ).not.toHaveCount(0);
});

test("a refused query names the field", async ({ page }) => {
  await page.goto("/plaene/neu");
  await page.getByLabel("Welche Geräte").fill("frist:");
  await expect(page.locator(".field-error").first()).toBeVisible();
  await expect(page.getByLabel("Welche Geräte")).toHaveAttribute("aria-invalid", "true");
});
