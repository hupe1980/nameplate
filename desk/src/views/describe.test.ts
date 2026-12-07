import { describe, expect, it } from "vitest";
import { details, kindOf } from "./describe.ts";

describe("the Lebenslauf's words", () => {
  it("names the kind in German and keeps an unknown one as it is", () => {
    expect(kindOf({ kind: "installed" }, "x")).toBe("Eingebaut");
    expect(kindOf({ kind: "something-new" }, "x")).toBe("something-new");
  });

  it("says what a fact holds, dates the German way", () => {
    expect(details({ kind: "device-received", marking: "M19", verified: "2019-03-04" })).toEqual([
      "Kennzeichnung M19",
      "geeicht am 04.03.2019",
    ]);
    expect(details({ kind: "installed", place: "DE0001", role: "meter" })).toEqual([
      "DE0001 · Zähler",
    ]);
    expect(details({ kind: "lot-extended", years: 5, tests_began: 2026 })).toEqual([
      "+5 Jahre, Prüfungen ab 2026",
    ]);
  });

  it("shows hostile text as text: it is only ever a string", () => {
    expect(details({ kind: "installed", place: "<img src=x onerror=alert(1)>" })).toEqual([
      "<img src=x onerror=alert(1)>",
    ]);
  });
});
