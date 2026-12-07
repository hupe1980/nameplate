// KI-Vorschläge in the desk. Without a model the desk shows no AI affordance at all (the
// main server). With the reference stand-in (`NAMEPLATE_MODEL=reference:evals`, a second
// server at NAMEPLATE_AI_URL) a question fills the chips, a plate photo is compared field by
// field and an export gets a judged profile; each proposal marked as generated. Nothing here
// confirms, so the shared register stays as it is.
// [007-ki-raender/SR-007] [007-ki-raender/SR-009]

import { resolve } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

const AI = process.env.NAMEPLATE_AI_URL ?? "http://127.0.0.1:8081";
const EVALS = resolve(import.meta.dirname, "../../evals");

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

test("without a model there is no AI affordance", async ({ page }) => {
  await page.goto("/geraete");
  await expect(page.getByRole("button", { name: "Finden" })).toBeVisible();
  await expect(page.getByRole("button", { name: /Fragen/ })).toHaveCount(0);
  await page.goto("/geraet/G-0011686");
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("G-0011686");
  await expect(page.getByRole("button", { name: /Typenschild prüfen/ })).toHaveCount(0);
});

test.describe("with the reference model", () => {
  test.use({ baseURL: AI });

  test("a question becomes the chips, marked as generated", async ({ page }) => {
    await page.goto("/geraete");
    const field = page.getByRole("searchbox", { name: "Abfrage" });
    await field.fill("Gaszähler, deren Frist 2027 endet");
    await page.getByRole("button", { name: /Fragen/ }).click();
    await expect(page).toHaveURL(/q=sparte%3Agas(\+|%20)frist%3A2027/);
    const note = page.getByRole("region", { name: "KI-Vorschlag" });
    await expect(note).toContainText("Aus deiner Frage „Gaszähler, deren Frist 2027 endet“.");
    await expect(note).toContainText("KI-generiert");
    await expect(page.getByRole("row", { name: /Sparte Gas/ })).toBeVisible();
    await axe(page);
    // Another query: the note belonged to the question, not to what follows.
    await field.fill("sparte:wasser");
    await page.getByRole("button", { name: "Finden" }).click();
    await expect(note).toHaveCount(0);
  });

  test("a plate photo is compared with the register, field by field", async ({ page }) => {
    await page.goto("/geraet/G-0011686");
    await page
      .locator('input[type="file"]')
      .setInputFiles(resolve(EVALS, "typenschilder/img/typenschilder-001.png"));
    const note = page.getByRole("region", { name: "Typenschild prüfen" });
    await expect(note.getByRole("row", { name: /Kennzeichnung M22 M24 weicht ab/ })).toBeVisible();
    await expect(note).toContainText(
      "Fristende laut Register 31.12.2032, mit der Kennzeichnung vom Schild 31.12.2030.",
    );
    await expect(note.getByRole("button", { name: "Kennzeichnung M22 übernehmen" })).toBeVisible();
    await axe(page);
  });

  test("an export gets a profile, judged over the whole file", async ({ page }) => {
    await page.goto("/abgleich");
    await page
      .locator('input[type="file"]')
      .setInputFiles(resolve(EVALS, "dialekte/stadtwerk-excel.csv"));
    await page.getByRole("button", { name: /Profil vorschlagen/ }).click();
    const note = page.getByRole("region", { name: "Profil vorschlagen" });
    await expect(note).toContainText("Liest besser.");
    await expect(note).toContainText("→ 0 von 200 Zeilen");
    await expect(note.getByRole("link", { name: "Profil herunterladen" })).toBeVisible();
    await axe(page);
  });
});
