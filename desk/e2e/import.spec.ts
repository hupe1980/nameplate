// The Abgleich page: choose a profile, drop a file, read the preview. A preview writes
// nothing, so this runs beside the other specs on the shared register. Values from the
// file are text: markup in a cell is shown literally and runs nothing.
// [003-abgleich/SR-002]

import AxeBuilder from "@axe-core/playwright";
import { expect, test } from "@playwright/test";

const HOSTILE = `<img src=x onerror="window.__pwned=1">`;
const CSV = [
  "flag;designation;row;serial;number;marking",
  `EMH;eHZ;6.3;E2E${Date.now()};E2E-1;M19`,
  `XX;eHZ;6.3;2;E2E-2;M19`,
  `EMH;eHZ;6.3;3;E2E-3;${HOSTILE}`,
].join("\n");

test("a file is previewed, its refusals named, nothing written", async ({ page, request }) => {
  let dialogs = 0;
  page.on("dialog", async (d) => {
    dialogs += 1;
    await d.dismiss();
  });
  page.on("pageerror", (e) => {
    throw e;
  });
  await page.goto("/abgleich");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Abgleich");
  await expect(page.getByRole("radio", { name: /SAP IS-U/ })).toBeVisible();
  await page.getByRole("button", { name: /Welche Spalten liest/ }).click();
  await expect(page.getByRole("region", { name: "Spalten des Profils" })).toContainText(
    "Gerätenummer",
  );

  await page.locator('input[type="file"]').setInputFiles({
    name: "export.csv",
    mimeType: "text/csv",
    buffer: Buffer.from(CSV),
  });
  const refused = page.getByRole("region", { name: "Abgewiesene Zeilen" });
  await expect(refused).toContainText("flag-malformed");
  await expect(refused).toContainText(HOSTILE);
  await expect(page.locator('img[src="x"]')).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Übernehmen" })).toBeDisabled();
  await page.getByLabel("Dein Kürzel").fill("e2e");
  await expect(page.getByRole("button", { name: "Übernehmen" })).toBeEnabled();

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
  expect(
    await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned),
  ).toBeUndefined();
  expect(dialogs).toBe(0);
  const found = await request.get("/api/v1/search?q=E2E-1");
  expect((await found.json()).devices ?? []).toEqual([]);
});
