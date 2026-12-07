import { describe, expect, it } from "vitest";
import { count, day, instant, month, monthShort, share, year } from "./format.ts";

// The tests run in New York (vite.config.ts): a day that is only right in Germany fails.
describe("format", () => {
  it("rearranges a business day without a clock", () => {
    expect(day("2026-12-31")).toBe("31.12.2026");
    expect(day("2027-01-01")).toBe("01.01.2027");
    expect(day(null)).toBe("");
    expect(year("2031-12-31")).toBe(2031);
  });
  it("shows an instant in Berlin", () => {
    expect(instant("2024-03-01T23:30:00Z")).toBe("02.03.2024, 00:30");
    expect(instant("2024-07-01T06:00:00Z")).toBe("01.07.2024, 08:00");
  });
  it("writes numbers the German way", () => {
    expect(count(53464)).toBe("53.464");
    expect(share(1, 3)).toBe("33,3 %");
    expect(share(0, 0)).toBe("0 %");
  });
  it("names a month without a clock", () => {
    expect(month("2027-03")).toBe("März 2027");
    expect(month("2027-12")).toBe("Dezember 2027");
    expect(month("2027-13")).toBe("2027-13");
    expect(monthShort("2027-03")).toBe("03/27");
  });
});
