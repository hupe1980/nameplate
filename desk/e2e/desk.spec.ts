// The desk as a planner uses it, against Stadtwerke Musterstadt served by nameplated:
// every view is axe-clean, the keyboard reaches everything, time travel is a URL.

import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";

/** No WCAG 2.2 AA violation, in light and in dark. */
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
  // No view may ever open a dialog or log an error.
  page.on("dialog", (d) => {
    throw new Error(`dialog: ${d.message()}`);
  });
  page.on("pageerror", (e) => {
    throw e;
  });
});

test("the horizon leads to the overdue devices and to one of them", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { level: 1, name: "Fristenhorizont" })).toBeVisible();
  await axe(page);
  await page
    .getByRole("link", { name: /überfällig/ })
    .first()
    .click();
  await expect(page).toHaveURL(/\/geraete\?q=status%3Aabgelaufen%2Cvorzeitig/);
  await expect(page.getByRole("heading", { level: 1, name: "Geräte" })).toBeVisible();
  await axe(page);
  await page.getByRole("region", { name: "Gefundene Geräte" }).getByRole("link").first().click();
  await expect(page).toHaveURL(/\/geraet\//);
  await expect(page.getByRole("heading", { name: "Warum?" })).toBeVisible();
  await axe(page);
});

test("the heat table is walked with the arrow keys", async ({ page }) => {
  await page.goto("/");
  const first = page.getByRole("table").getByRole("link").first();
  await first.focus();
  await page.keyboard.press("ArrowRight");
  await expect(first).not.toBeFocused();
});

test("⌘K finds a device by its number", async ({ page, request }) => {
  const due = await (await request.get("/api/v1/devices?limit=1")).json();
  await page.goto("/");
  await page.keyboard.press("Control+k");
  await page.getByRole("searchbox").fill(due.items[0].number);
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(new RegExp(`/geraet/${due.items[0].device}`));
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(due.items[0].number);
});

test("the scrubber travels back to the first recording and the page says so", async ({
  page,
  request,
}) => {
  const due = await (
    await request.get(`/api/v1/devices?q=${encodeURIComponent("befund:überfällig")}&limit=1`)
  ).json();
  await page.goto(`/geraet/${due.items[0].device}`);
  const slider = page.getByRole("slider");
  await slider.focus();
  await page.keyboard.press("Home");
  await slider.blur();
  await expect(page).toHaveURL(/known_at=/);
  await expect(page.getByText(/^Zeitreise:/)).toBeVisible();
  await axe(page);
  await page.getByRole("button", { name: "Zurück zu heute" }).click();
  await expect(page).not.toHaveURL(/known_at=/);
});

test("a page that does not exist says so, and an unknown device too", async ({ page }) => {
  await page.goto("/gibt-es-nicht");
  await expect(page.getByRole("heading", { name: "Diese Seite gibt es nicht" })).toBeVisible();
  await page.goto("/geraet/kein-geraet");
  await expect(page.getByText("Zu diesem Schlüssel ist kein Gerät erfasst.")).toBeVisible();
});

test("every response carries the policy; the page's style nonce is fresh", async ({ request }) => {
  const a = await request.get("/");
  const b = await request.get("/geraet/x");
  const csp = a.headers()["content-security-policy"] ?? "";
  expect(csp).not.toContain("unsafe");
  expect(csp).toMatch(/style-src 'self' 'nonce-[A-Za-z0-9+/=]{24}'/);
  expect(b.headers()["content-security-policy"]).not.toBe(csp);
  const api = await request.get("/api/v1/horizon");
  expect(api.headers()["content-security-policy"]).toContain("default-src 'none'");
});
