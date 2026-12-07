import { describe, expect, it } from "vitest";
import { and, at, bauart, dueIn, value, without } from "./query.ts";

describe("query", () => {
  it("quotes a value only when it must", () => {
    expect(value("EMH")).toBe("EMH");
    expect(value("eHZ-K 100")).toBe('"eHZ-K 100"');
    expect(value("a,b")).toBe('"a,b"');
    expect(value("-x")).toBe('"-x"');
    expect(value('Zoll"3')).toBe("Zoll*3");
    expect(bauart("EMH", "eHZ K")).toBe('hersteller:EMH bauart:"eHZ K"');
  });
  it("writes a year, or its rest", () => {
    expect(dueIn(2027)).toBe("frist:2027");
    expect(dueIn(2026, "2026-11-02")).toBe("frist:02.11.2026..31.12.2026");
  });
  it("joins and drops terms", () => {
    const terms = [{ text: "frist:2027" }, { text: "sparte:gas" }, { text: "-ist:lager" }];
    expect(without(terms, 1)).toBe("frist:2027 -ist:lager");
    expect(and("", "befund:bald", " ")).toBe("befund:bald");
  });
  it("finds the word a refusal points at, counting characters", () => {
    expect(at("frsit:2027 x", 1)).toEqual({ before: "", word: "frsit", after: ":2027 x" });
    expect(at("status:abgelaufn,vorzeitig", 8).word).toBe("abgelaufn");
    expect(at("bauart:ä statsu:x", 10)).toEqual({
      before: "bauart:ä ",
      word: "statsu",
      after: ":x",
    });
    expect(at("x", 9)).toEqual({ before: "x", word: "", after: "" });
  });
});
