// A fact's content as the German lines the Lebenslauf shows. Pure: the content is the
// API's (`nameplate.fact/1` without the envelope); the words are the catalogue's.

import { day } from "../format/format.ts";
import { t } from "../i18n/de.ts";

type Content = Record<string, unknown>;

const text = (v: unknown) => (typeof v === "string" ? v : undefined);
const num = (v: unknown) => (typeof v === "number" ? v : undefined);

/** What kind of fact, in German. */
export function kindOf(content: Content | null | undefined, fallback: string): string {
  const k = text(content?.kind) ?? fallback;
  return t.kind[k] ?? k;
}

/** The fact's details: a short line each, without the kind. */
export function details(content: Content | null | undefined): string[] {
  if (!content) return [];
  const out: string[] = [];
  const marking = text(content.marking);
  if (marking) out.push(`${t.fact.marking} ${marking}`);
  const verified = text(content.verified);
  if (verified) out.push(t.fact.verified(day(verified)));
  const placed = text(content.placed_on_market);
  if (placed) out.push(t.fact.placed(day(placed)));
  const place = text(content.place);
  const role = text(content.role);
  if (place) out.push(role ? `${place} · ${t.role[role] ?? role}` : place);
  if (content.unused_over_a_year === true) out.push(t.fact.unused);
  const checked = text(content.checked);
  if (checked) out.push(t.fact.checked(day(checked)));
  const ground = num(content.ground);
  if (ground !== undefined) out.push(t.fact.ground(ground));
  const years = num(content.years);
  const began = num(content.tests_began);
  if (years !== undefined && began !== undefined) out.push(t.fact.lot(years, began));
  const lot = text(content.lot);
  if (lot) out.push(t.fact.lotNumber(lot));
  const designation = text(content.designation);
  if (designation)
    out.push(
      [text(content.flag), designation, text(content.row) && `Nr. ${content.row}`]
        .filter(Boolean)
        .join(" · "),
    );
  return out;
}
