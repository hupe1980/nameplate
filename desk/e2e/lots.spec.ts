// Lose: the setup asked once, the lots as a countdown, one lot with its Losakte and the
// Bescheid form, reachable by keyboard, without axe violations in light and dark. The form
// is filled but not sent: a Bescheid would move the shared register's Fristen.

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
  page.on("pageerror", (e) => {
    throw e;
  });
});

test("lots are a countdown, a lot has its Losakte and its Bescheid form", async ({ page }) => {
  await page.goto("/lose");
  await expect(page.getByRole("heading", { level: 1, name: "Lose" })).toBeVisible();
  await expect(page.getByText("Wo und wie schnell tauschst du?")).toBeVisible();
  await axe(page);

  await page.getByLabel("Bundesland").selectOption("NW");
  await expect(page.getByText("Die Entscheidung trifft die Eichbehörde.")).toBeVisible();
  const savable = page.getByRole("region", { name: /Rettbar/ });
  await expect(savable.getByRole("row").nth(1)).toBeVisible();
  await axe(page);

  await savable.getByRole("row").nth(1).getByRole("link").click();
  await expect(page).toHaveURL(/\/lose\/[0-9a-f-]+\.\d{4}\.\d+/);
  await expect(page.getByText("Spätester sicherer Prüfbeginn")).toBeVisible();
  await expect(page.getByRole("link", { name: "Losakte (CSV)" })).toHaveAttribute(
    "href",
    /\/losakte\.csv/,
  );
  await expect(page.getByRole("heading", { name: "Herleitung" })).toBeVisible();
  await axe(page);

  // The Bescheid form by keyboard alone.
  await page.getByRole("button", { name: "Bescheid erfassen" }).focus();
  await page.keyboard.press("Enter");
  await page.getByLabel("Bescheid vom").fill("2026-10-15");
  await page.getByLabel("Verlängerung (Jahre)").fill("5");
  await page.getByLabel("Dein Kürzel").fill("e2e");
  await expect(page.getByRole("button", { name: /Bescheid erfassen für/ })).toBeEnabled();
  await axe(page);

  // Its members are a query, and each member's page leads back to the lot.
  const lot = new URL(page.url()).pathname;
  await page.getByRole("link", { name: "Geräte zeigen" }).click();
  await expect(page).toHaveURL(/\/geraete\?.*q=los/);
  await page.getByRole("table").getByRole("link").first().click();
  await page.getByRole("link", { name: "Stichprobe und spätester Prüfbeginn" }).click();
  await expect(page).toHaveURL(new RegExp(lot.replace(/\./g, "\\.")));
});
