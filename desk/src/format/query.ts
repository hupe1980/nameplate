// Queries the desk writes itself, in the grammar nameplated reads (docs: Abfragen). The
// server is the only reader: what it answers with `query` and `terms` is canonical, and the
// desk builds links from it rather than parsing.

import { day } from "./format.ts";

/**
 * A text value as the grammar takes it: quoted when it holds a space, comma or colon. A
 * quote cannot be written inside quotes, so it becomes `*`, which matches it.
 */
export function value(v: string): string {
  const w = v.replaceAll('"', "*");
  return /[\s,:]/.test(w) || w.startsWith("-") ? `"${w}"` : w;
}

/** The devices of one Bauart. */
export function bauart(flag: string, designation: string): string {
  return `hersteller:${value(flag)} bauart:${value(designation)}`;
}

/** Due in a year; from `from` on, when the year has begun. */
export function dueIn(year: number, from?: string): string {
  return from ? `frist:${day(from)}..31.12.${year}` : `frist:${year}`;
}

/** Overdue on the Stichtag: ended, or ended early. */
export const overdue = "status:abgelaufen,vorzeitig";

/** The terms joined again, one left out. */
export function without(terms: readonly { text: string }[], index: number): string {
  return terms
    .filter((_, i) => i !== index)
    .map((x) => x.text)
    .join(" ");
}

/** And: two queries, either may be empty. */
export function and(...parts: string[]): string {
  return parts.filter((p) => p.trim() !== "").join(" ");
}

/**
 * The word a refusal points at: from the 1-based character `position` to the next space,
 * comma or colon, in characters (code points, as nameplated counts).
 */
export function at(q: string, position: number): { before: string; word: string; after: string } {
  const chars = Array.from(q);
  const start = Math.min(Math.max(position - 1, 0), chars.length);
  let end = start;
  while (end < chars.length && !/[\s,:]/.test(chars[end] ?? "")) end += 1;
  return {
    before: chars.slice(0, start).join(""),
    word: chars.slice(start, end).join(""),
    after: chars.slice(end).join(""),
  };
}
