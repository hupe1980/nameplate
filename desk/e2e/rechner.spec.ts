// 001-eichfrist-regel/SR-001: the public calculator inserts nothing from the address as markup and runs
// under its own policy. The site is built for a local address (its links are absolute)
// and served as files, as GitHub Pages serves it; the policy is the page's own <meta>.
// Needs zola and the browser module (`just wasm`).

import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { extname, join, normalize, resolve } from "node:path";
import { expect, test } from "@playwright/test";

const site = resolve(import.meta.dirname, "../../site");
const PORT = 4173;
const root = mkdtempSync(join(tmpdir(), "nameplate-site-"));
const TYPES: Record<string, string> = {
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript",
  ".css": "text/css",
  ".wasm": "application/wasm",
  ".svg": "image/svg+xml",
};

const zola = (() => {
  try {
    execFileSync("zola", ["--version"], { stdio: "ignore" });
    return true;
  } catch {
    return false;
  }
})();
test.skip(
  !zola || !existsSync(join(site, "static/rechner/nameplate.wasm")),
  "needs zola and just wasm",
);

let server: Server;
let base = "";

test.beforeAll(async () => {
  execFileSync(
    "zola",
    ["build", "--base-url", `http://127.0.0.1:${PORT}`, "--output-dir", root, "--force"],
    {
      cwd: site,
      stdio: "ignore",
    },
  );
  server = createServer((req, res) => {
    let path = normalize(decodeURIComponent(new URL(req.url ?? "/", "http://x").pathname));
    if (path.endsWith("/")) path += "index.html";
    const file = join(root, path);
    if (!file.startsWith(root) || !existsSync(file)) {
      res.writeHead(404).end();
      return;
    }
    res.writeHead(200, { "content-type": TYPES[extname(file)] ?? "application/octet-stream" });
    res.end(readFileSync(file));
  });
  await new Promise<void>((ok) => server.listen(PORT, "127.0.0.1", ok));
  base = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

test.afterAll(() => server.close());

test("a hostile marking in the link is shown as text and creates no element", async ({ page }) => {
  let dialogs = 0;
  page.on("dialog", async (d) => {
    dialogs += 1;
    await d.dismiss();
  });
  const marking = "<img src=x onerror=window.__pwned=1>";
  await page.goto(
    `${base}/rechner/?op=eichfrist&start=marking&marking=${encodeURIComponent(marking)}`,
  );
  const result = page.locator("#result");
  await expect(result).toHaveAttribute("aria-busy", "false");
  await expect(page.locator("#request")).toContainText(marking);
  await expect(page.locator('img[src="x"]')).toHaveCount(0);
  expect(
    await page.evaluate(() => (window as unknown as { __pwned?: number }).__pwned),
  ).toBeUndefined();
  expect(dialogs).toBe(0);
});
