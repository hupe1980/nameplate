// [002-register/SR-010] Text that came from a fact is shown as text. A device is recorded with markup
// in its external id, its source and its marking; the desk must show it literally,
// create no element from it and run no script.

import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import { expect, test } from "@playwright/test";

const daemon = resolve(import.meta.dirname, "../../target/debug/nameplated");
const HOSTILE = `<img src=x onerror="window.__pwned=1">`;

test.skip(!process.env.NAMEPLATE_DATABASE_URL, "needs NAMEPLATE_DATABASE_URL to record the fact");

test("hostile text in a fact renders literally", async ({ page, request }) => {
  const any = await (await request.get("/api/v1/devices?limit=1")).json();
  const bauart = (await (await request.get(`/api/v1/devices/${any.items[0].device}`)).json()).bauart
    .id;
  const id = crypto.randomUUID();
  const serial = `H${Date.now()}`;
  const fact = {
    id: crypto.randomUUID(),
    recorded_at: new Date().toISOString(),
    effective: new Date().toISOString().slice(0, 10),
    source: HOSTILE,
    kind: "device-received",
    device: id,
    bauart,
    serial,
    number: serial,
    external_ids: [{ owner: "sap", kind: "equipment", id: `${HOSTILE}${serial}` }],
  };
  execFileSync(daemon, ["record"], {
    input: JSON.stringify(fact),
    stdio: ["pipe", "inherit", "inherit"],
  });

  let dialogs = 0;
  page.on("dialog", async (d) => {
    dialogs += 1;
    await d.dismiss();
  });
  await page.goto(`/geraet/${id}`);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText(serial);
  await expect(page.locator(".plate-ids")).toContainText(HOSTILE);
  await expect(page.locator(".timeline")).toContainText(HOSTILE);
  await expect(page.locator('img[src="x"]')).toHaveCount(0);
  expect(
    await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned),
  ).toBeUndefined();
  expect(dialogs).toBe(0);
});
