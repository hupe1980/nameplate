import { defineConfig, devices } from "@playwright/test";

// The desk as nameplated serves it (`just desk-e2e` builds it, seeds Musterstadt at a
// fixed Stichtag and starts `nameplated serve --today 2026-11-02`). The browser is the
// Chrome on this machine (or CI's): no download.
export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  reporter: process.env.CI ? "github" : "list",
  use: {
    baseURL: process.env.NAMEPLATE_DESK_URL ?? "http://127.0.0.1:8080",
    channel: "chrome",
    locale: "de-DE",
    timezoneId: "Europe/Berlin",
    trace: "retain-on-failure",
  },
  projects: [{ name: "chrome", use: { ...devices["Desktop Chrome"], channel: "chrome" } }],
});
