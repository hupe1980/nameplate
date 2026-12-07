// The only place a date, an instant or a number becomes text. Business days stay ISO
// strings („2026-11-02") and are rearranged, never passed through `Date`, so a desk in
// another time zone shows the same day. Instants are shown in Berlin.

const numbers = new Intl.NumberFormat("de-DE");
const instants = new Intl.DateTimeFormat("de-DE", {
  timeZone: "Europe/Berlin",
  day: "2-digit",
  month: "2-digit",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
});

/** „2026-11-02" → „02.11.2026"; anything else unchanged. */
export function day(iso: string | null | undefined): string {
  if (!iso) return "";
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(iso);
  return m ? `${m[3]}.${m[2]}.${m[1]}` : iso;
}

/** The year of an ISO day. */
export function year(iso: string): number {
  return Number.parseInt(iso.slice(0, 4), 10);
}

/** An RFC 3339 instant as Berlin wall-clock time: „01.03.2024, 09:00". */
export function instant(rfc3339: string | null | undefined): string {
  if (!rfc3339) return "";
  const t = new Date(rfc3339);
  return Number.isNaN(t.getTime()) ? rfc3339 : instants.format(t);
}

/** A count as a German reader writes it: 53.464. */
export function count(n: number): string {
  return numbers.format(n);
}

/** A share with one decimal: „23,1 %". */
export function share(n: number, of: number): string {
  if (of <= 0) return "0 %";
  const tenths = Math.round((n * 1000) / of);
  return `${Math.floor(tenths / 10)},${tenths % 10} %`;
}

/** A file's size: „812 KB", „1,4 MB". */
export function size(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  if (bytes < 1_000_000) return `${Math.round(bytes / 1000)} KB`;
  const tenths = Math.round(bytes / 100_000);
  return `${Math.floor(tenths / 10)},${tenths % 10} MB`;
}

const MONTHS = [
  "Januar",
  "Februar",
  "März",
  "April",
  "Mai",
  "Juni",
  "Juli",
  "August",
  "September",
  "Oktober",
  "November",
  "Dezember",
];

/** „2027-03" → „März 2027"; anything else unchanged. */
export function month(iso: string | null | undefined): string {
  if (!iso) return "";
  const m = /^(\d{4})-(\d{2})$/.exec(iso);
  const name = m ? MONTHS[Number.parseInt(m[2] ?? "", 10) - 1] : undefined;
  return m && name ? `${name} ${m[1]}` : iso;
}

/** „2027-03" → „03/27": a month where space is short. */
export function monthShort(iso: string): string {
  const m = /^\d{2}(\d{2})-(\d{2})$/.exec(iso);
  return m ? `${m[2]}/${m[1]}` : iso;
}
