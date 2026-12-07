import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// In dev, Vite is the desk's origin and hands `/api` to nameplated (`just serve`), so
// the browser talks to one origin as it does in production, where nameplated serves
// both the API and this build.
export default defineConfig(({ command }) => ({
  plugins: [react()],
  ...(command === "serve"
    ? {
        server: {
          port: 5173,
          strictPort: true,
          proxy: { "/api": process.env.NAMEPLATE_API ?? "http://127.0.0.1:8080" },
        },
      }
    : {}),
  build: { target: "es2023", sourcemap: true, assetsInlineLimit: 0 },
  test: {
    environment: "jsdom",
    setupFiles: ["src/test-setup.ts"],
    include: ["src/**/*.test.{ts,tsx}"],
    env: { TZ: "America/New_York" },
  },
}));
